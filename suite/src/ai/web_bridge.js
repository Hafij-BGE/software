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
    }),
  });
})();
