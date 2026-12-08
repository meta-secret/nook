import { existsSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import type { Plugin } from 'vite'

// Only the extension:dev task supplies this verified public directory. The unified
// app shell gets the development stamp; the landing and archived apps keep theirs.
export function localDevelopmentReaders(directory: string): Plugin {
  return {
    name: 'local-development-readers',
    transformIndexHtml(html, context) {
      if (!context.filename.endsWith('/app/index.html')) return html
      return [
        {
          tag: 'script',
          attrs: { type: 'application/json', id: 'nook-release-build' },
          children: readFileSync(join(directory, 'release.json'), 'utf8')
            .trim()
            .replaceAll('<', '\\u003c'),
          injectTo: 'head',
        },
      ]
    },
    configureServer(server) {
      server.middlewares.use((request, response, next) => {
        const [path = '', query] = (request.url || '').split('?', 2)
        if (!/^\/(?:simple(?:\/|$)|releases\/v[\w.+-]+(?:\/|$))/.test(path)) {
          if (
            path === '/releases/index.json' &&
            !existsSync(join(directory, path))
          ) {
            response.statusCode = 503
            response.end()
            return
          }
          next()
          return
        }
        // Public files bypass Vite HTML transforms and retain their published bytes.
        if (!/^\/[\w./+-]+$/.test(path) || path.split('/').includes('..')) {
          response.statusCode = 404
          response.end()
          return
        }
        const normalized = path.replace(/\/$/, '')
        const candidates = [normalized + '/index.html', normalized + '.html']
        if (path === '/simple' || /^\/releases\/v[\w.+-]+$/.test(path)) {
          response.statusCode = 302
          response.setHeader(
            'Location',
            path + '/' + (query ? '?' + query : ''),
          )
          response.end()
          return
        }
        const alias = candidates.find((candidate) =>
          existsSync(join(directory, candidate)),
        )
        if (alias) request.url = alias + (query ? '?' + query : '')
        else if (!existsSync(join(directory, path))) {
          response.statusCode = 404
          response.end()
          return
        }
        next()
      })
    },
  }
}
