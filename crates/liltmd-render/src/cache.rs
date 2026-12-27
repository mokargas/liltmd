use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use egui::epaint::text::TextOptions;
use egui::{Context, FontDefinitions, FontInsert, Id};

/// Cheap, allocation-free identity of the font configuration that affects
/// text metrics. Cached layouts hold geometry only; text galleys are always
/// laid out fresh at paint time so a reset or rebuild of the font atlas can
/// never leave stale references behind.
#[derive(Clone, PartialEq)]
pub(crate) struct FontProbe {
    ppp_bits: u32,
    options: TextOptions,
    definitions_ptr: usize,
    definitions_hash: u64,
    discovered_hash: u64,
}

fn hash_font_data(data: &egui::FontData, h: &mut DefaultHasher) {
    let bytes = data.bytes();
    (bytes.as_ptr() as usize).hash(h);
    bytes.len().hash(h);
    data.index.hash(h);
    data.tweak.scale.to_bits().hash(h);
    data.tweak.y_offset_factor.to_bits().hash(h);
    data.tweak.y_offset.to_bits().hash(h);
    data.tweak.thin_space_width.to_bits().hash(h);
    data.tweak.tab_size.to_bits().hash(h);
}

fn hash_definitions(defs: &FontDefinitions) -> u64 {
    let mut h = DefaultHasher::new();
    defs.font_data.len().hash(&mut h);
    for (name, data) in &defs.font_data {
        name.hash(&mut h);
        (Arc::as_ptr(data) as usize).hash(&mut h);
        hash_font_data(data, &mut h);
    }
    defs.families.len().hash(&mut h);
    for (family, names) in &defs.families {
        family.hash(&mut h);
        names.hash(&mut h);
    }
    h.finish()
}

fn hash_discovered(fonts: &[FontInsert]) -> u64 {
    let mut h = DefaultHasher::new();
    fonts.len().hash(&mut h);
    for font in fonts {
        font.name.hash(&mut h);
        hash_font_data(&font.data, &mut h);
        font.families.len().hash(&mut h);
        for family in &font.families {
            family.family.hash(&mut h);
            family.priority.hash(&mut h);
        }
    }
    h.finish()
}

pub(crate) fn font_probe(ctx: &Context) -> FontProbe {
    let ppp_bits = ctx.pixels_per_point().to_bits();
    let (options, definitions_ptr, definitions_hash, discovered_hash) = ctx.fonts(|fonts| {
        let defs = fonts.definitions();
        (
            *fonts.options(),
            defs as *const FontDefinitions as usize,
            hash_definitions(defs),
            hash_discovered(fonts.discovered_fonts()),
        )
    });
    FontProbe {
        ppp_bits,
        options,
        definitions_ptr,
        definitions_hash,
        discovered_hash,
    }
}

#[derive(Clone)]
pub(crate) struct LruCache<K, V> {
    cap: usize,
    tick: u64,
    map: HashMap<K, (V, u64)>,
}

impl<K: Eq + Hash + Clone, V> LruCache<K, V> {
    pub(crate) fn new(cap: usize) -> Self {
        Self {
            cap,
            tick: 0,
            map: HashMap::new(),
        }
    }

    pub(crate) fn clear(&mut self) {
        self.map.clear();
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.map.len()
    }

    pub(crate) fn get(&mut self, key: &K) -> Option<&V> {
        self.tick = self.tick.wrapping_add(1);
        let tick = self.tick;
        self.map.get_mut(key).map(|(value, used)| {
            *used = tick;
            &*value
        })
    }

    pub(crate) fn insert(&mut self, key: K, value: V) {
        if self.cap == 0 {
            return;
        }
        self.tick = self.tick.wrapping_add(1);
        let tick = self.tick;
        if let Some((_, used)) = self.map.get_mut(&key) {
            *used = tick;
            self.map.insert(key, (value, tick));
            return;
        }
        if self.map.len() >= self.cap {
            if let Some(oldest) = self
                .map
                .iter()
                .min_by_key(|(_, (_, used))| *used)
                .map(|(key, _)| key.clone())
            {
                self.map.remove(&oldest);
            }
        }
        self.map.insert(key, (value, tick));
    }
}

pub(crate) fn with_cache<T, R>(ctx: &Context, id: &'static str, f: impl FnOnce(&mut T) -> R) -> R
where
    T: 'static + Clone + Send + Sync + Default,
{
    ctx.data_mut(|data| {
        let cache = data.get_temp_mut_or_insert_with(Id::unique(id), T::default);
        f(cache)
    })
}
