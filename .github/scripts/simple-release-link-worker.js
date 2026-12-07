/** @param {unknown} value @returns {value is Record<string,unknown>} */
function isCatalog(value) {
  return typeof value === 'object' && Boolean(value) && !Array.isArray(value);
}

/** @param {Request} request @param {{ASSETS:{fetch(input:URL):Promise<Response>}}} env */
async function redirectRelease(request, env) {
  if (request.method !== 'GET' && request.method !== 'HEAD')
    return new Response('Method not allowed', {
      status: 405,
      headers: { Allow: 'GET, HEAD' },
    });
  const incoming = new URL(request.url);
  const hosts = await env.ASSETS.fetch(new URL('/hosts.json', incoming));
  if (!hosts.ok)
    return new Response('Release catalog unavailable', { status: 503 });
  /** @type {unknown} */
  const catalog = await hosts.json();
  if (!isCatalog(catalog)) return new Response('503', { status: 503 });
  const path = catalog[incoming.hostname];
  if (typeof path !== 'string') return new Response('404', { status: 404 });
  const target = new URL('https://simple.nokey.sh');
  target.pathname = path + incoming.pathname.slice(1);
  target.search = incoming.search;
  return Response.redirect(target.href, 302);
}
export default { fetch: redirectRelease };
