use std::collections::HashMap;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crossbeam_channel::{unbounded, Receiver, Sender};
use liltmd_core::document::TextSnapshot;
use liltmd_core::search::{find_matches, SearchQuery};

pub const SYNC_SEARCH_LIMIT: usize = 400_000;

pub enum SearchText {
    Shared(Arc<String>),
    Snapshot(TextSnapshot),
}

impl SearchText {
    fn search(self, query: &SearchQuery) -> Result<Vec<Range<usize>>, String> {
        match self {
            SearchText::Shared(text) => find_matches(text.as_str(), query),
            SearchText::Snapshot(snapshot) => {
                let text = snapshot.into_text();
                find_matches(&text, query)
            }
        }
    }
}

struct SearchRequest {
    doc_id: u64,
    revision: u64,
    generation: u64,
    query: SearchQuery,
    text: SearchText,
}

enum SearchMessage {
    Request(SearchRequest),
    Forget(u64),
}

pub struct SearchResult {
    pub doc_id: u64,
    pub revision: u64,
    pub generation: u64,
    pub result: Result<Vec<Range<usize>>, String>,
}

pub struct SearchService {
    worker: Option<SearchWorker>,
}

impl SearchService {
    pub fn new() -> Self {
        Self { worker: None }
    }

    fn worker(&mut self) -> &mut SearchWorker {
        self.worker.get_or_insert_with(SearchWorker::start)
    }

    pub fn request(
        &mut self,
        doc_id: u64,
        revision: u64,
        generation: u64,
        query: SearchQuery,
        text: SearchText,
    ) {
        self.worker()
            .request(doc_id, revision, generation, query, text);
    }

    pub fn forget(&mut self, doc_id: u64) {
        if let Some(worker) = &mut self.worker {
            worker.forget(doc_id);
        }
    }

    pub fn try_recv(&mut self) -> Result<SearchResult, crossbeam_channel::TryRecvError> {
        let Some(worker) = &self.worker else {
            return Err(crossbeam_channel::TryRecvError::Empty);
        };
        let result = worker.rx.try_recv();
        if matches!(result, Err(crossbeam_channel::TryRecvError::Disconnected)) {
            self.worker = None;
        }
        result
    }
}

struct SearchWorker {
    tx: Sender<SearchMessage>,
    rx: Receiver<SearchResult>,
    latest: Arc<Mutex<HashMap<u64, u64>>>,
    shutdown: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl SearchWorker {
    fn start() -> Self {
        let (tx, req_rx) = unbounded::<SearchMessage>();
        let (res_tx, rx) = unbounded::<SearchResult>();
        let latest: Arc<Mutex<HashMap<u64, u64>>> = Arc::new(Mutex::new(HashMap::new()));
        let shutdown = Arc::new(AtomicBool::new(false));
        let latest_worker = Arc::clone(&latest);
        let shutdown_worker = Arc::clone(&shutdown);
        let handle = std::thread::Builder::new()
            .name("liltmd-search".into())
            .spawn(move || {
                let mut pending: HashMap<u64, SearchRequest> = HashMap::new();
                while let Ok(first) = req_rx.recv() {
                    if shutdown_worker.load(Ordering::Relaxed) {
                        break;
                    }
                    pending.clear();
                    Self::merge(first, &mut pending);
                    while let Ok(next) = req_rx.try_recv() {
                        Self::merge(next, &mut pending);
                    }
                    for (_, req) in pending.drain() {
                        if Self::is_stale(&latest_worker, req.doc_id, req.generation) {
                            continue;
                        }
                        let SearchRequest {
                            doc_id,
                            revision,
                            generation,
                            query,
                            text,
                        } = req;
                        let result = text.search(&query);
                        if Self::is_stale(&latest_worker, doc_id, generation) {
                            continue;
                        }
                        let _ = res_tx.send(SearchResult {
                            doc_id,
                            revision,
                            generation,
                            result,
                        });
                    }
                }
            })
            .ok();
        Self {
            tx,
            rx,
            latest,
            shutdown,
            handle,
        }
    }

    fn merge(message: SearchMessage, pending: &mut HashMap<u64, SearchRequest>) {
        match message {
            SearchMessage::Request(req) => {
                pending.insert(req.doc_id, req);
            }
            SearchMessage::Forget(doc_id) => {
                pending.remove(&doc_id);
            }
        }
    }

    fn is_stale(latest: &Arc<Mutex<HashMap<u64, u64>>>, doc_id: u64, generation: u64) -> bool {
        latest
            .lock()
            .map(|map| map.get(&doc_id).copied() != Some(generation))
            .unwrap_or(true)
    }

    fn request(
        &self,
        doc_id: u64,
        revision: u64,
        generation: u64,
        query: SearchQuery,
        text: SearchText,
    ) {
        if let Ok(mut map) = self.latest.lock() {
            map.insert(doc_id, generation);
        }
        let _ = self.tx.send(SearchMessage::Request(SearchRequest {
            doc_id,
            revision,
            generation,
            query,
            text,
        }));
    }

    fn forget(&self, doc_id: u64) {
        if let Ok(mut map) = self.latest.lock() {
            map.remove(&doc_id);
        }
        let _ = self.tx.send(SearchMessage::Forget(doc_id));
    }
}

impl Drop for SearchWorker {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        let (dummy_tx, _) = unbounded::<SearchMessage>();
        let _ = std::mem::replace(&mut self.tx, dummy_tx);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[test]
fn disconnected_worker_finishes_the_pending_search_with_an_error() {
    let mut service = SearchService::new();
    let worker = service.worker();
    worker.tx = unbounded().0;
    worker.handle.take().unwrap().join().unwrap();
    service.request(
        1,
        2,
        3,
        SearchQuery::default(),
        SearchText::Shared(Arc::default()),
    );
    assert!(matches!(
        service.try_recv(),
        Err(crossbeam_channel::TryRecvError::Disconnected)
    ));
    assert!(service.worker.is_none());
}
