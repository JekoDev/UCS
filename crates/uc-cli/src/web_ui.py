

# UC forms for the current route table
from html import escape
from secrets import token_urlsafe
from string import Template


def render_forms():
    nonce = token_urlsafe(24)
    links, cards = [], []
    for index, (path, names, _) in enumerate(getattr(uc_routes, "_uc_api_routes", ())):
        title = escape(path.rsplit("/", 1)[-1].replace("-", " ").replace("_", " ").capitalize())
        route = escape(path)
        links.append(f'<a href="#route-{index}">{route}</a>')
        fields = "".join(
            f'<label>{escape(name)}<input name="{escape(name)}" type="text"></label>'
            for name in names
        )
        cards.append(f"""<article id="route-{index}" data-route="{route}">
          <h2>{title}</h2><code>GET {route}</code>
          <form action="{route}" method="get" autocomplete="off">
            {fields or '<p>No parameters</p>'}
            <button type="submit">Run request</button>
          </form>
          <output aria-live="polite" aria-label="Response for {route}"></output>
        </article>""")
    for path, kind, _ in getattr(uc_routes, "_uc_post_routes", ()):
        index = len(cards)
        route = escape(path)
        label = escape(kind)
        links.append(f'<a href="#route-{index}">{route}</a>')
        cards.append(f"""<article id="route-{index}" data-route="{route}" data-method="POST">
          <h2>{label}</h2><code>POST {route}</code>
          <form action="{route}" method="post" autocomplete="off">
            <label>JSON body<textarea name="body" rows="8" required spellcheck="false"></textarea></label>
            <button type="submit" disabled>Run request</button>
            <noscript>JSON requests require JavaScript.</noscript>
          </form>
          <output aria-live="polite" aria-label="Response for {route}"></output>
        </article>""")
    headers = {
        "Cache-Control": "no-store",
        "Referrer-Policy": "no-referrer",
        "Content-Security-Policy": (
            f"default-src 'none'; script-src 'nonce-{nonce}'; style-src 'nonce-{nonce}'; "
            "connect-src 'self'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'"
        ),
    }
    return Template("""<!doctype html>
<html lang="en"><head>
<meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>UC · Route explorer</title>
<style nonce="$nonce">
*{box-sizing:border-box}
body{margin:0;background:#f3f6f1;color:#152f2b;font:1rem/1.5 system-ui,sans-serif}
main{max-width:72rem;margin:auto;padding:clamp(1rem,5vw,4rem)}
header{border-top:4px solid #197558;padding-top:1.5rem}
strong{color:#17664d;letter-spacing:.13em;font-size:.81rem}
h1{font-size:clamp(2rem,6vw,3.8rem);letter-spacing:-.05em;line-height:1.1;margin:.6rem 0}
h2{font-size:1.4rem;margin:0 0 .4rem}
p,code{color:#48635e}
nav{display:flex;flex-wrap:wrap;gap:.45rem 1rem;margin:1.5rem 0}
a{color:#12654e;text-underline-offset:.25rem}
section{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,19rem),1fr));gap:1rem}
article{display:flex;flex-direction:column;background:white;border:1px solid #cddbd6;
  border-radius:1rem;padding:1.5rem;scroll-margin:1rem}
article:target{border-color:#197558}
article,a{overflow-wrap:anywhere;min-width:0}
form{flex:1;display:flex;flex-direction:column;gap:1rem;margin-top:1rem}
label{font-weight:600}
textarea{resize:vertical;max-width:100%}
input,textarea,button{display:block;width:100%;font:inherit;padding:.7rem;border-radius:.5rem}
input,textarea{border:1px solid #859e97;margin-top:.3rem}
button{background:#12654e;color:white;font-weight:600;cursor:pointer;border:none;margin-top:auto}
button:disabled{background:#47625a;cursor:progress}
:focus-visible{outline:3px solid #935719;outline-offset:3px}
output{display:block;white-space:pre-wrap;background:#e8f4eb;padding:.8rem;margin-top:1rem;border-radius:.5rem}
output:empty{display:none}
output[data-state="error"]{background:#fff0eb;color:#8c3020}
</style></head>
<body><main><header><strong>UC / LOCAL DEVELOPMENT</strong><h1>Route explorer</h1>
<p>Run a request against this app. Keep sensitive data out of query strings.</p></header>
<nav aria-label="Routes">$links</nav>
<section aria-label="Request forms">$cards</section>
</main><script nonce="$nonce">
UC_FORM_SCRIPT
</script></body></html>""").substitute(
        nonce=nonce, links="".join(links),
        cards="".join(cards) or "<p>No routes yet. Add @api to a UC function, generate and restart.</p>"
    ), headers
