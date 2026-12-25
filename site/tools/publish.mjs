/* Makes the folder that Cloudflare Pages serves: node site/tools/publish.mjs <address> <folder>
   Only the public files are copied. The repository address comes from the git remote, so it is not written in the page. */
import {createHash} from 'node:crypto';
import {execFileSync} from 'node:child_process';
import {cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {join} from 'node:path';

const [address, out] = process.argv.slice(2), site = join(import.meta.dirname, '..'), root = join(site, '..');
if (!/^https:\/\/[a-z0-9.-]+$/.test(address || '') || !out) { console.error('Usage: publish.mjs https://address folder'); process.exit(2); }
const repo = execFileSync('git', ['-C', root, 'remote', 'get-url', 'origin'], {encoding:'utf8'}).trim().replace(/\.git$/, '');
if (!/^https:\/\/github\.com\/[\w.-]+\/[\w.-]+$/.test(repo)) throw new Error('The origin is not an https address of GitHub');
const from = {'Memorie.dmg':'dist/Memorie.dmg', 'Memorie.dmg.sha256':'dist/Memorie.dmg.sha256', 'Memorie.tar.gz':'dist/Memorie.tar.gz', 'Memorie.tar.gz.sha256':'dist/Memorie.tar.gz.sha256', 'install.sh':'scripts/install.sh', 'llms.txt':'llms.txt'};
const missing = Object.values(from).filter(f => !existsSync(join(root, f)));
if (missing.length) { console.error(`Nothing was published. Missing: ${missing.join(', ')}`); process.exit(1); }
const checked = name => { const sum = createHash('sha256').update(readFileSync(join(root, from[name]))).digest('hex'); if (readFileSync(join(root, from[name+'.sha256']), 'utf8').trim().split(/\s+/)[0] !== sum) throw new Error(`${name} does not match its checksum`); return sum; };
const sums = ['Memorie.dmg', 'Memorie.tar.gz'].map(name => `${checked(name)}  ${name}`);

rmSync(out, {recursive:true, force:true}); mkdirSync(join(out, '.well-known'), {recursive:true});
for (const f of ['scene.js', 'map.js', 'still', 'social.jpg', 'icon.svg', 'icon.png']) if (existsSync(join(site, f))) cpSync(join(site, f), join(out, f), {recursive:true});
for (const [name, file] of Object.entries(from)) cpSync(join(root, file), join(out, name));
const page = readFileSync(join(site, 'index.html'), 'utf8').replaceAll('https://getmemorie.pages.dev', address).replace('content="social.jpg"', `content="${address}/social.jpg"`).replace('<meta property="og:type"', `<link rel="canonical" href="${address}/">\n<meta property="og:url" content="${address}/">\n<meta property="og:type"`);
writeFileSync(join(out, 'index.html'), page);
const lost = `<!DOCTYPE html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Page not found, Memorie</title><link rel="icon" href="/icon.svg" type="image/svg+xml"><style>:root{color-scheme:light dark}body{margin:0;padding:12vh clamp(20px,4.6vw,88px);background:light-dark(#fff,#101214);color:light-dark(#14171a,#f2f4f5);font:17px/1.4 -apple-system,BlinkMacSystemFont,"Segoe UI",system-ui,sans-serif}h1{margin:0 0 12px;font-size:clamp(35px,5vw,72px);line-height:1.05;letter-spacing:-.032em}a{color:inherit;text-underline-offset:4px}</style><main><h1>Page not found</h1><p><a href="/">Go to Memorie</a></p></main></html>\n`;
writeFileSync(join(out, '404.html'), lost);

/* Only the code and the styles written in the page may run: each one is allowed by its hash. */
const hashes = tag => [...(page+lost).matchAll(new RegExp(`<${tag}>([\\s\\S]*?)</${tag}>`, 'g'))].map(m => `'sha256-${createHash('sha256').update(m[1]).digest('base64')}'`).join(' ');
const policy = ["default-src 'none'", `script-src 'self' ${hashes('script')}`, `style-src ${hashes('style')}`, "img-src 'self' data: blob:", "base-uri 'none'", "form-action 'none'", "frame-ancestors 'none'", 'upgrade-insecure-requests'].join('; ');
writeFileSync(join(out, '_headers'), `/*
  Content-Security-Policy: ${policy}
  Strict-Transport-Security: max-age=31536000
  X-Content-Type-Options: nosniff
  X-Frame-Options: DENY
  Referrer-Policy: no-referrer
  Cross-Origin-Opener-Policy: same-origin
  Cross-Origin-Resource-Policy: same-origin
  Permissions-Policy: accelerometer=(), camera=(), display-capture=(), geolocation=(), gyroscope=(), microphone=(), midi=(), payment=(), usb=()
  ! Access-Control-Allow-Origin
/Memorie.dmg
  Content-Type: application/x-apple-diskimage
  Content-Disposition: attachment; filename="Memorie.dmg"
/Memorie.tar.gz
  Content-Type: application/gzip
/install.sh
  Content-Type: text/plain; charset=utf-8
/llms.txt
  Content-Type: text/plain; charset=utf-8
`);
writeFileSync(join(out, '_redirects'), `/source ${repo} 302\n/results ${repo}/blob/main/docs/evaluation.md 302\n/privacy ${repo}/blob/main/docs/PRIVACY.md 302\n/security ${repo}/security/advisories/new 302\n/trust ${repo}/blob/main/docs/trust.md 302\n/releases ${repo}/releases 302\n`);
writeFileSync(join(out, '.well-known/security.txt'), `Contact: ${address}/security\nExpires: ${new Date(Date.now()+360*864e5).toISOString().slice(0, 19)}Z\nPreferred-Languages: en\nCanonical: ${address}/.well-known/security.txt\n`);
/* Its links are relative to the repository, and the site does not have those files. */
writeFileSync(join(out, 'llms.txt'), readFileSync(join(root, 'llms.txt'), 'utf8').replace(/\]\((?!https:)/g, `](${repo}/blob/main/`));
console.log(sums.join('\n'));
