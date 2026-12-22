import { createSignal, onCleanup, type Accessor, type Setter } from "solid-js";
import { canUseWebviewSpeech, getApiKey } from "../../lib/tauri";
import { showToast } from "../../stores/toastStore";
import { createVoiceController, type VoiceController } from "../../lib/voice";
import { activeLocale } from "../../lib/i18n";

export function useVoiceDictation(
  inputValue: Accessor<string>,
  setInputValue: Setter<string>,
  getInputRef: () => HTMLTextAreaElement | undefined,
  autoResize: (el: HTMLTextAreaElement) => void,
) {
  const [voiceState, setVoiceState] = createSignal<"idle" | "listening" | "transcribing">("idle");
  const [voiceBaseInput, setVoiceBaseInput] = createSignal("");
  let voiceCtrl: VoiceController | null = null;

  async function toggleVoiceInput() {
    if (voiceState() === "listening") {
      voiceCtrl?.stop();
      return;
    }
    if (voiceState() === "transcribing") return;

    // Guard against macOS TCC SIGABRT when running as an unbundled `tauri dev` binary
    const speechSafe = await canUseWebviewSpeech().catch(() => false);
    if (!speechSafe) {
      const el = getInputRef();
      if (el) el.focus();
      showToast(
        "Voice mic requires the bundled Mako Code.app on macOS (dev binary is blocked by macOS TCC). Press Fn twice for instant macOS Dictation!",
        "info",
        6000
      );
      return;
    }

    setVoiceBaseInput(inputValue());
    voiceCtrl = createVoiceController({
      lang: activeLocale(),
      onInterim: (text) => {
        const base = voiceBaseInput().trim();
        const combined = base ? `${base} ${text}` : text;
        setInputValue(combined);
        const el = getInputRef(); if (el) autoResize(el);
      },
      onFinal: (text) => {
        const base = voiceBaseInput().trim();
        const combined = base ? `${base} ${text}` : text;
        setInputValue(combined);
        const el = getInputRef();
        if (el) {
          autoResize(el);
          el.focus();
        }
      },
      onStateChange: (s) => setVoiceState(s),
      onError: (msg) => showToast(msg, "error"),
      transcribeBlob: async (blob) => {
        const openaiKey = await getApiKey("openai").catch(() => null);
        if (!openaiKey) {
          throw new Error("Add an OpenAI API key for Whisper fallback, or press Fn twice for native macOS Dictation.");
        }
        const form = new FormData();
        form.append("file", blob, "voice.webm");
        form.append("model", "whisper-1");
        const resp = await fetch("https://api.openai.com/v1/audio/transcriptions", {
          method: "POST",
          headers: { Authorization: `Bearer ${openaiKey}` },
          body: form,
        });
        if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
        const data = await resp.json();
        return data.text || "";
      },
    });
    await voiceCtrl.start();
  }

  onCleanup(() => {
    voiceCtrl?.stop();
  });

  return { voiceState, toggleVoiceInput };
}
