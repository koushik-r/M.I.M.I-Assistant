const esbuild = require('esbuild');
const fs = require('fs');
const path = require('path');
const out = path.join(__dirname, 'web');
fs.rmSync(out, { recursive: true, force: true });
fs.mkdirSync(out, { recursive: true });

esbuild.buildSync({
  entryPoints: [path.join(__dirname, 'renderer/app.js')], outdir: out, entryNames: 'app', bundle: true, splitting: true, format: 'esm',
  target: 'chrome120', minify: true, legalComments: 'none', logLevel: 'info',
});

const html = fs.readFileSync(path.join(__dirname, 'renderer/index.html'), 'utf8')
  .replace(/\s*<meta http-equiv="Content-Security-Policy"[^>]*>/, '')          // the shell sets the policy
  .replace('../theme.css', 'theme.css').replace('../theme.js', 'theme.js').replace('dist/app.js', 'app.js')
  .replace('<script src="theme.js"></script>', '<script src="theme.js"></script>\n  <script src="bridge.js"></script>');
fs.writeFileSync(path.join(out, 'index.html'), html);
for (const f of ['theme.css', 'theme.js']) fs.copyFileSync(path.join(__dirname, f), path.join(out, f));
fs.copyFileSync(path.join(__dirname, 'renderer/styles.css'), path.join(out, 'styles.css'));
for (const f of ['bridge.js', 'companions.html', 'companions.js']) fs.copyFileSync(path.join(__dirname, 'web-src', f), path.join(out, f));
for (const page of ['status']) {
  const h = fs.readFileSync(path.join(__dirname, `${page}.html`), 'utf8')
    .replace(/\s*<meta http-equiv="Content-Security-Policy"[^>]*>/, '')
    .replace('<script src="theme.js"></script>', '<script src="theme.js"></script><script src="bridge.js"></script>');
  fs.writeFileSync(path.join(out, `${page}.html`), h);
  fs.copyFileSync(path.join(__dirname, `${page}.js`), path.join(out, `${page}.js`));
}
fs.copyFileSync(path.join(__dirname, 'settings.js'), path.join(out, 'settings.js'));
fs.copyFileSync(path.join(__dirname, 'docs.js'), path.join(out, 'docs.js'));   // the Guide page   // Settings is a layer inside the status page
console.log('web/ ready');
