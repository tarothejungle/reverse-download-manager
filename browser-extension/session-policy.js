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
