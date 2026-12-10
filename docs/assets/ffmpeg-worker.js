// Real same-origin worker entry for @ffmpeg/ffmpeg 0.12.
// The page passes this file's relative URL as classWorkerURL.
// Do not replace this with a blob: URL: a blob module worker fails in
// real browsers with "Cannot find module 'blob:...'".
// When exporting this page elsewhere (e.g. GitHub Pages docs/), copy this
// file along, keeping it at assets/ffmpeg-worker.js next to index.html.
import "https://cdn.jsdelivr.net/npm/@ffmpeg/ffmpeg@0.12.15/dist/esm/worker.js";
