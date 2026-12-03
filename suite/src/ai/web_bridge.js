// Runs in the AI website shown in Ask AI's Web view. The suite calls
// window.__craftAi.insert(text) to put text into the site's prompt box. It never presses Send.
(() => {
  if (window.__craftAi) return;
  const BOXES = [
    "rich-textarea .ql-editor[contenteditable='true']", // Gemini
    "#prompt-textarea",                                  // ChatGPT
    "div.ProseMirror[contenteditable='true']",           // Claude, Le Chat
    "#userInput",                                        // Copilot
    "#ask-input",                                        // Perplexity
    "#chat-input",                                       // DeepSeek
    "div[contenteditable='true'][role='textbox']",
    "textarea:not([readonly]):not([disabled])",
    "[contenteditable='true']",
  ];
  const visible = (el) => !!el && el.getClientRects().length > 0;
  const findBox = () => BOXES.flatMap((s) => [...document.querySelectorAll(s)]).find(visible);
  Object.defineProperty(window, "__craftAi", {
    value: Object.freeze({
      insert(text) {
        const box = findBox();
        if (!box) return false;
        box.focus();
        if (box.tagName === "TEXTAREA") {
          const set = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value").set;
          set.call(box, (box.value ? box.value + "\n\n" : "") + text);
          box.dispatchEvent(new Event("input", { bubbles: true }));
          return true;
        }
        return document.execCommand("insertText", false, text);
      },
      // Inserts as soon as the prompt box shows (the page may still be loading); gives up after 20 s.
      insertSoon(text) {
        let tries = 0;
        const go = () => {
          if (window.__craftAi.insert(text) || ++tries > 66) return;
          setTimeout(go, 300);
        };
        go();
      },
    }),
  });
  // Text sent before the view existed (Shift+F1 with the panel closed): once, on the site itself.
  const p = window.__craftAiPending;
  if (p && location.origin === p.origin) {
    const key = "__craftAiDone_" + p.id;
    try {
      if (!sessionStorage.getItem(key)) {
        sessionStorage.setItem(key, "1");
        window.__craftAi.insertSoon(p.text);
      }
    } catch (_) {
      window.__craftAi.insertSoon(p.text);
    }
  }
})();
