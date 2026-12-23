function browserSessionAllowed(link) {
  try {
    const url = new URL(link);
    if (url.username || url.password) return false;
    if (url.protocol === 'https:') return true;
    if (url.protocol !== 'http:') return false;
    // URL canonicalizes IPv4 and IPv6 before this exact loopback check.
    return url.hostname === 'localhost' || url.hostname === '[::1]' ||
      /^127(?:\.(?:\d{1,3})){3}$/.test(url.hostname);
  } catch { return false; }
}
// Chrome match patterns ignore ports, and a pattern that carries one
// (`https://host:2083/*`) is stored but matches nothing. The cookies API then
// answers with an empty list even though the cookie exists. Always hand Chrome
// a port-less host pattern.
function hostPattern(link) {
  const url = new URL(link);
  return `${url.protocol}//${url.hostname}/*`;
}
