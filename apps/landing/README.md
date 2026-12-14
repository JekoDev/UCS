# UC Studio product site

Deploy only the contents of [site](site/) at [www.leafy-paw.com/ucs/](https://www.leafy-paw.com/ucs/). The host should redirect /ucs to /ucs/ and serve index.html by default. Both language pages work from disk. No API, cookies, analytics or remote fonts are required.

- English starts at index.html and German at de.html.
- Run `node apps/landing/build.mjs` from the repository root after changing page content. Edit the CSS, SVG and player script in site directly.
- The public source ZIP follows main. Keep binary downloads off the site while the Windows release is a draft. Both languages link directly to the [LeafyPaw support profile](https://buymeacoffee.com/leafypaw) without loading third-party widgets.
- The five screenshots and three silent clips show an isolated Windows WebView2 test build with a synthetic project and the local compiler. The local project path was hidden. Playback is 10 frames per second. The clips show live draft edits, changing output languages and previewing SQLite exports.
- The two share images capture the localized page at 1200 by 630. When replacing media, review the frames and metadata for private information and update the SHA-256 values in media.json. The inventory rejects changed binaries.
- Run `node --test scripts/check-source.test.mjs` and `node scripts/check-source.mjs` before shipping. Verify links, keyboard controls, video playback and the language switch under the deployment path.

The studio application, Windows packages and project sources stay outside the deployment folder.

