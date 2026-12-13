// Run with @resvg/resvg-js 2.6.2 on NODE_PATH and macOS iconutil installed.
const { Resvg } = require('@resvg/resvg-js');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const { execFileSync } = require('node:child_process');
// Use the same facet edges on every desktop. Only the platform mask differs.
const artwork = ['Chevron', 'Wings', 'Star'].map(name => {
    const file = path.join(__dirname, 'Generals.icon', 'Assets', name + '.svg');
    const layer = fs.readFileSync(file, 'utf8').match(/<svg[^>]*>([\s\S]+)<\/svg>/);
    if (!layer) throw new Error('Invalid artwork: ' + file);
    return layer[1].trim();
});
const source = fs.readFileSync(path.join(__dirname, 'desktop-template.svg'), 'utf8')
    .replace('<!-- insignia -->', artwork.join('\n      '));
const temporary = fs.mkdtempSync(path.join(os.tmpdir(), 'generals-icons-'));
for (const dark of [false, true]) {
    const base = path.join(__dirname, dark ? 'generals-dark' : 'generals');
    const svg = dark ? source.replace('#34668b', '#203854').replace('#113754', '#091927')
        .replace('#061525', '#030911').replace('#b3d1e5', '#6586a0')
        .replace('#182733', '#375266').replace('#ffce63', '#ffdb7b') : source;
    const iconset = path.join(temporary, 'AppIcon.iconset');
    fs.mkdirSync(iconset, { recursive: true });
    function render(width, mac) {
        const data = mac ? svg : svg.replace('0 0 512 512', '34 34 444 444').replace('width="512" height="512"', 'width="444" height="444"');
        return new Resvg(data, {fitTo: {mode: 'width', value: width}}).render().asPng();
    }
    for (const size of [16, 32, 128, 256, 512]) {
        for (const scale of [1, 2]) {
            const name = 'icon_' + size + 'x' + size + (scale === 2 ? '@2x' : '') + '.png';
            fs.writeFileSync(path.join(iconset, name), render(size * scale, true));
        }
    }
    execFileSync('iconutil', ['-c', 'icns', iconset, '-o', base + '.icns']);
    fs.writeFileSync(base + '.png', render(256, false));
    fs.writeFileSync(base + '.svg', svg);
    const sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256];
    const images = sizes.map(size => render(size, false));
    const header = Buffer.alloc(6 + sizes.length * 16);
    header.writeUInt16LE(1, 2);
    header.writeUInt16LE(sizes.length, 4);
    let offset = header.length;
    sizes.forEach((size, i) => {
        const start = 6 + i * 16;
        header[start] = header[start + 1] = size % 256;
        header.writeUInt16LE(1, start + 4);
        header.writeUInt16LE(32, start + 6);
        header.writeUInt32LE(images[i].length, start + 8);
        header.writeUInt32LE(offset, start + 12);
        offset += images[i].length;
    });
    fs.writeFileSync(base + '.ico', Buffer.concat([header, ...images]));
}
fs.rmSync(temporary, { recursive: true });
