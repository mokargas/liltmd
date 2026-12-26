## Frame times

| Benchmark | Document | Preset | Frame p50 (ms) | Frame p90 (ms) | Frame p99 (ms) | Frame max (ms) |
| --- | --- | --- | ---: | ---: | ---: | ---: |
| `large-wysiwyg` | 164 KB / 4,205 lines / 1,464 blocks | WYSIWYG preset (Visual + Preview) | 2.20 | 5.74 | 10.71 | 13.83 |
| `large-source` | 164 KB / 4,205 lines | Source preset | 10.47 | 12.37 | 17.46 | 18.68 |
| `large-reading` | 164 KB / 4,205 lines | Reading preset (Preview only) | 1.25 | 3.97 | 7.64 | 17.60 |
| `large-split` | 164 KB / 4,205 lines | Split preset (Source + Preview) | 11.19 | 15.62 | 23.34 | 28.01 |
| `huge-wysiwyg` | 1.6 MB / 42,041 lines / 14,640 blocks | WYSIWYG preset | 10.30 | 12.36 | 14.16 | 19.64 |
| `huge-reading` | 1.6 MB / 42,041 lines | Reading preset | 3.48 | 5.95 | 7.53 | 9.50 |

## Edit-to-preview

| Benchmark | Document | Preset | Edit→parse p50 (ms) | Edit→parse p95 (ms) | Samples |
| --- | --- | --- | ---: | ---: | ---: |
| `large-wysiwyg` | 164 KB / 4,205 lines / 1,464 blocks | WYSIWYG preset (Visual + Preview) | 3.45 | 4.81 | 40 |
| `large-source` | 164 KB / 4,205 lines | Source preset | 2.89 | 3.18 | 40 |
| `large-reading` | 164 KB / 4,205 lines | Reading preset (Preview only) | 3.25 | 4.17 | 40 |
| `large-split` | 164 KB / 4,205 lines | Split preset (Source + Preview) | 3.14 | 4.50 | 40 |
| `huge-wysiwyg` | 1.6 MB / 42,041 lines / 14,640 blocks | WYSIWYG preset | 74.81 | 91.28 | 39 |
| `huge-reading` | 1.6 MB / 42,041 lines | Reading preset | 80.97 | 97.54 | 39 |

## Startup & memory

| Benchmark | Document | Preset | Startup (ms) | RSS (MiB) | Frames measured | Bytes |
| --- | --- | --- | ---: | ---: | ---: | ---: |
| `large-wysiwyg` | 164 KB / 4,205 lines / 1,464 blocks | WYSIWYG preset (Visual + Preview) | 650.70 | 283.20 | 85 | 164182 |
| `large-source` | 164 KB / 4,205 lines | Source preset | 519.08 | 264.50 | 85 | 164182 |
| `large-reading` | 164 KB / 4,205 lines | Reading preset (Preview only) | 523.41 | 238.50 | 85 | 164182 |
| `large-split` | 164 KB / 4,205 lines | Split preset (Source + Preview) | 567.66 | 270.10 | 85 | 164182 |
| `huge-wysiwyg` | 1.6 MB / 42,041 lines / 14,640 blocks | WYSIWYG preset | 621.27 | 311.10 | 211 | 1641460 |
| `huge-reading` | 1.6 MB / 42,041 lines | Reading preset | 562.25 | 293.50 | 213 | 1641460 |
