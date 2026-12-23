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
const dmg = join(root, 'dist/Memorie.dmg'), sum = createHash('sha256').update(readFileSync(dmg)).digest('hex');
if (!readFileSync(dmg+'.sha256', 'utf8').startsWith(sum)) throw new Error('Memorie.dmg does not match its checksum');

rmSync(out, {recursive:true, force:true}); mkdirSync(join(out, '.well-known'), {recursive:true});
for (const f of ['scene.js', 'map.js', 'still', 'social.jpg', 'icon.svg', 'icon.png']) if (existsSync(join(site, f))) cpSync(join(site, f), join(out, f), {recursive:true});
cpSync(dmg, join(out, 'Memorie.dmg')); cpSync(dmg+'.sha256', join(out, 'Memorie.dmg.sha256'));
const page = readFileSync(join(site, 'index.html'), 'utf8').replace('content="social.jpg"', `content="${address}/social.jpg"`).replace('<meta property="og:type"', `<link rel="canonical" href="${address}/">\n<meta property="og:url" content="${address}/">\n<meta property="og:type"`);
writeFileSync(join(out, 'index.html'), page);
writeFileSync(join(out, '404.html'), '<!DOCTYPE html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>Page not found, Memorie</title><h1>Page not found</h1><p><a href="/">Go to Memorie</a></p></html>\n');

/* Only the code and the styles written in the page may run: each one is allowed by its hash. */
const hashes = tag => [...page.matchAll(new RegExp(`<${tag}>([\\s\\S]*?)</${tag}>`, 'g'))].map(m => `'sha256-${createHash('sha256').update(m[1]).digest('base64')}'`).join(' ');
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
`);
writeFileSync(join(out, '_redirects'), `/source ${repo} 302\n/results ${repo}/blob/main/docs/evaluation.md 302\n/security ${repo}/security/advisories/new 302\n`);
writeFileSync(join(out, '.well-known/security.txt'), `Contact: ${address}/security\nExpires: ${new Date(Date.now()+360*864e5).toISOString().slice(0, 19)}Z\nPreferred-Languages: en\nCanonical: ${address}/.well-known/security.txt\n`);
console.log(sum);
