/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:20:02.527042
+ Revised: 	2026/12/23 15:20:02.527042
*/

// Forwards the service's public name to its tunnel name, so the public name can be two levels deep and still
// get a free certificate (Workers custom domains). Nothing is cached or changed. The tunnel's name is the
// Worker's variable TUNNEL_HOST (docs/deployment.md).
export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    url.hostname = env.TUNNEL_HOST;
    return fetch(new Request(url, request));
  },
};
