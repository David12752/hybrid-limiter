import { defineConfig, Plugin } from 'vite';
import react from '@vitejs/plugin-react';
import { viteSingleFile } from 'vite-plugin-singlefile';
import fs from 'fs';
import path from 'path';

/**
 * WebView2's NavigateToString() silently drops <script type="module"> tags.
 * This plugin post-processes the final dist/index.html (after viteSingleFile
 * has inlined everything) to strip the `type="module"` attribute while
 * preserving deferred execution so the inlined React bundle still runs after
 * the body markup (including `#root`) has been parsed.
 */
function webview2Compat(): Plugin {
  return {
    name: 'webview2-compat',
    apply: 'build',
    enforce: 'post',
    writeBundle(options) {
      const outDir = options.dir ?? 'dist';
      const htmlPath = path.join(outDir, 'index.html');
      if (fs.existsSync(htmlPath)) {
        let html = fs.readFileSync(htmlPath, 'utf8');
        // Strip type="module" so WebView2 runs the inlined IIFE bundle as a
        // classic script, but keep `defer` because module scripts are deferred
        // by default and React expects `#root` to exist before mounting.
        html = html.replace(/<script type="module"[^>]*>/g, '<script defer>');
        fs.writeFileSync(htmlPath, html);
        console.log('[webview2-compat] Stripped type="module" from', htmlPath);
      }
    },
  };
}

export default defineConfig({
  plugins: [react(), viteSingleFile(), webview2Compat()],
  build: {
    target: 'es2015',
    assetsInlineLimit: 100_000_000,
    cssCodeSplit: false,
    rollupOptions: {
      output: {
        format: 'iife',
        inlineDynamicImports: true,
      },
    },
  },
});
