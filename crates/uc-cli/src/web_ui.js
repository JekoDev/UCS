for (const card of document.querySelectorAll("article[data-route]")) {
  const form = card.querySelector("form");
  const button = card.querySelector("button");
  const output = card.querySelector("output");
  const post = card.dataset.method === "POST";
  if (post) button.disabled = false;
  card.addEventListener("submit", async event => {
    event.preventDefault();
    if (button.disabled) return;
    const query = post ? "" : new URLSearchParams(new FormData(form)).toString();
    button.disabled = true;
    output.dataset.state = "pending";
    output.textContent = "Running…";
    const controller = new AbortController();
    const timeout = setTimeout(() => controller.abort(), 15000);
    try {
      const response = await fetch(card.dataset.route + (query ? "?" + query : ""), {
        ...(post ? {method:"POST", headers:{"Content-Type":"application/json"}, body:card.querySelector("textarea").value} : {}),
        signal: controller.signal, cache: "no-store", redirect: "error"
      });
      if (!response.ok) {
        output.dataset.state = "error";
        output.textContent = "Request failed (HTTP " + response.status + ").";
        return;
      }
      const data = await response.json();
      const value = data?.message;
      if (typeof value !== "string" && (value === null || typeof value !== "object")) {
        throw new Error("Missing message");
      }
      output.dataset.state = "success";
      output.textContent = typeof value === "string" ? value || "Empty response" : JSON.stringify(value, null, 2);
    } catch {
      output.dataset.state = "error";
      output.textContent = controller.signal.aborted ? "Request timed out." : "Could not read the response.";
    } finally {
      clearTimeout(timeout);
      button.disabled = false;
    }
  });
}
