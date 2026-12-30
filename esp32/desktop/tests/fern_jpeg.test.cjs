const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const path = require('node:path');

const html = fs.readFileSync(path.join(__dirname, '..', 'src', 'fern.html'), 'utf8');
const source = html.slice(html.indexOf('async function bild('), html.indexOf('function s(m)'));

function empfaenger() {
    const calls = [];
    const x = {
        drawImage: (im, sx, sy, sw, sh, x, y, w, h) => calls.push(['jpeg', sx, sy, sw, sh, x, y, w, h, im.bytes]),
        createImageData: (w, h) => ({ data: new Uint8ClampedArray(w * h * 4) }),
        putImageData: (im, x, y) => calls.push(['rgb', x, y, [...new Uint32Array(im.data.buffer)]]),
    };
    const context = {
        x, F: Uint32Array.from({ length: 65536 }, (_, i) => i),
        Blob,
        createImageBitmap: async blob => ({ bytes: [...new Uint8Array(await blob.arrayBuffer())], close() { calls.push(['close']); } }),
    };
    vm.createContext(context);
    vm.runInContext(source, context);
    return { bild: context.bild, calls };
}

test('JPEG and lossless rectangles are drawn in order', async () => {
    const { bild, calls } = empfaenger();
    const bytes = Uint8Array.from([
        1, 16, 0, 32, 0, 0, 0, 3, 0, 2, 0, 4, 0, 0, 0, 0xff, 0xd8, 0xff, 0xd9,
        2, 0, 3, 0, 1, 0, 1, 0, 0x80, 0x34, 0x12,
    ]);
    await bild(bytes.buffer, () => true);
    assert.deepEqual(calls, [['jpeg', 0, 0, 3, 2, 16, 32, 3, 2, [255, 216, 255, 217]], ['close'], ['rgb', 2, 3, [0x1234]]]);
});

test('rejects truncated JPEG and discards a disconnected frame', async () => {
    const { bild, calls } = empfaenger();
    const bytes = Uint8Array.from([1, 0, 0, 0, 0, 0, 0, 3, 0, 2, 0, 4, 0, 0, 0, 0xff, 0xd8, 0xff, 0xd9]);
    await assert.rejects(bild(bytes.buffer.slice(0, -1), () => true), /JPEG length/);
    await bild(bytes.buffer, () => false);
    assert.deepEqual(calls, [['close']]);
});
