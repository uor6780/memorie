/* Makes the folder that Cloudflare Pages serves: node site/tools/publish.mjs <address> <folder> [--downloads folder] [--still folder]
   --downloads serves the files already released, instead of those in dist/. --figures tries a result that is not published,
   and works only with the address https://sample.invalid.
   Only the public files are copied. The repository address comes from the git remote, so it is not written in the page. */
import {createHash} from 'node:crypto';
import {execFileSync} from 'node:child_process';
import {cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {figures, fill, sheets} from './figures.mjs';

const args = process.argv.slice(2), after = f => { const i = args.indexOf(f); return i < 0 ? undefined : args.splice(i,2)[1]; }, given = after('--downloads'), stills = after('--still'), sample = after('--figures');
const [address, out] = args, site = join(import.meta.dirname, '..'), root = join(site, '..');
if (!/^https:\/\/[a-z0-9.-]+$/.test(address || '') || !out) { console.error('Usage: publish.mjs https://address folder'); process.exit(2); }
const repo = execFileSync('git', ['-C', root, 'remote', 'get-url', 'origin'], {encoding:'utf8'}).trim().replace(/\.git$/, '');
if (!/^https:\/\/github\.com\/[\w.-]+\/[\w.-]+$/.test(repo)) throw new Error('The origin is not an https address of GitHub');
const from = {'Memorie.dmg':'dist/Memorie.dmg', 'Memorie.dmg.sha256':'dist/Memorie.dmg.sha256', 'Memorie.tar.gz':'dist/Memorie.tar.gz', 'Memorie.tar.gz.sha256':'dist/Memorie.tar.gz.sha256', 'install.sh':'scripts/install.sh', 'llms.txt':'llms.txt'};
if (sample && address !== 'https://sample.invalid') throw new Error('Sample figures are never published');
const path = name => given ? join(given, name) : join(root, from[name]), missing = Object.keys(from).filter(name => !existsSync(path(name)));
if (missing.length) { console.error(`Nothing was published. Missing: ${missing.join(', ')}`); process.exit(1); }
const checked = name => { const sum = createHash('sha256').update(readFileSync(path(name))).digest('hex'); if (readFileSync(path(name+'.sha256'), 'utf8').trim().split(/\s+/)[0] !== sum) throw new Error(`${name} does not match its checksum`); return sum; };
/* Installed apps ask for these two, made by scripts/sign-update.sh. A site without them, or with those of another file, stops updating every app. */
const signed = given || sample ? [] : ['latest.json', 'latest.json.sig'];
for (const name of signed) if (!existsSync(join(root, 'dist', name))) throw new Error(`Nothing was published. Missing: ${name}. Run scripts/sign-update.sh`);
if (signed.length && JSON.parse(readFileSync(join(root, 'dist/latest.json'), 'utf8')).sha256 !== checked('Memorie.tar.gz')) throw new Error('latest.json is for another file: run scripts/sign-update.sh');
const sums = ['Memorie.dmg', 'Memorie.tar.gz'].map(name => `${checked(name)}  ${name}`);

const shown = figures(sample), pictures = stills || join(site, 'still'), drawn = JSON.parse(readFileSync(join(pictures, 'two.json'), 'utf8')).sheets;
if (drawn !== sheets(shown)) throw new Error(`The pictures show ${drawn} sheets and the figures ask for ${sheets(shown)}: run stills.mjs two`);
console.log(shown ? `Figures: ${shown.without} without, ${shown.with} with, ${shown.saved} saved, ${shown.percent}%` : 'No measured saving: the page shows no figure');

rmSync(out, {recursive:true, force:true}); mkdirSync(join(out, '.well-known'), {recursive:true});
for (const f of ['scene.js', 'map.js', 'social.jpg', 'icon.svg', 'icon.png']) if (existsSync(join(site, f))) cpSync(join(site, f), join(out, f), {recursive:true});
cpSync(pictures, join(out, 'still'), {recursive:true, filter:f => !f.endsWith('.json')});
for (const name of Object.keys(from)) cpSync(path(name), join(out, name));
for (const name of signed) cpSync(join(root, 'dist', name), join(out, name));
const page = fill(readFileSync(join(site, 'index.html'), 'utf8'), shown).replaceAll('https://getmemorie.pages.dev', address).replace('content="social.jpg"', `content="${address}/social.jpg"`).replace('<meta property="og:type"', `<link rel="canonical" href="${address}/">\n<meta property="og:url" content="${address}/">\n<meta property="og:type"`);
if (/\{\{|<!--\/?(un)?measured/.test(page)) throw new Error('The page still has marks to fill');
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
writeFileSync(join(out, 'llms.txt'), readFileSync(path('llms.txt'), 'utf8').replace(/\]\((?!https:)/g, `](${repo}/blob/main/`));
console.log(sums.join('\n'));
