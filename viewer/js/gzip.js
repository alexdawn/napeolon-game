// Gzip-compressed game logs (runs/**/*.jsonl.gz). Detected by the gzip magic bytes rather than
// the file name, so a server that already decoded the body (Content-Encoding: gzip) also works.

/** True if the bytes start with the gzip magic number (1f 8b). */
export function isGzip(bytes) {
  return bytes.length >= 2 && bytes[0] === 0x1f && bytes[1] === 0x8b;
}

/** Decode bytes to text, gunzipping first if they're gzip (concatenated members included). */
export async function bytesToText(buf) {
  const bytes = buf instanceof Uint8Array ? buf : new Uint8Array(buf);
  if (!isGzip(bytes)) return new TextDecoder().decode(bytes);
  if (typeof DecompressionStream === 'undefined') throw new Error('this browser cannot read gzip logs (no DecompressionStream)');
  const stream = new Blob([bytes]).stream().pipeThrough(new DecompressionStream('gzip'));
  return new Response(stream).text();
}

/** True for names the viewer treats as game logs. */
export function isLogName(name) {
  return /\.(jsonl|txt)(\.gz)?$/i.test(name) || /\.gz$/i.test(name);
}
