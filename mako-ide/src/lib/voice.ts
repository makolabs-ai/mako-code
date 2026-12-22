// Lightweight Voice Input helper for Mako Code IDE.
// Primary: Browser / WebKit SpeechRecognition (instant live interim transcript, $0).
// Fallback: MediaRecorder -> OpenAI-compatible /v1/audio/transcriptions when configured.

export interface VoiceSessionCallbacks {
  lang: string;
  onInterim: (text: string) => void;
  onFinal: (text: string) => void;
  onStateChange: (state: "idle" | "listening" | "transcribing") => void;
  onError: (message: string) => void;
  /** Optional fallback transcription callback when Web Speech API is unavailable */
  transcribeBlob?: (blob: Blob) => Promise<string>;
}

export interface VoiceController {
  start: () => Promise<void>;
  stop: () => void;
  isSupported: () => boolean;
}

function mapLocaleToBcp47(locale: string): string {
  const l = (locale || "en").toLowerCase();
  if (l.startsWith("zh")) return "zh-CN";
  if (l.startsWith("ja")) return "ja-JP";
  if (l.startsWith("ko")) return "ko-KR";
  if (l.startsWith("es")) return "es-ES";
  return "en-US";
}

export function createVoiceController(cb: VoiceSessionCallbacks): VoiceController {
  const SpeechRecCtor: any =
    typeof window !== "undefined"
      ? (window as any).SpeechRecognition || (window as any).webkitSpeechRecognition
      : null;

  let recognition: any = null;
  let mediaRecorder: MediaRecorder | null = null;
  let mediaStream: MediaStream | null = null;
  let audioChunks: Blob[] = [];
  let active = false;

  function cleanupMedia() {
    if (mediaStream) {
      for (const track of mediaStream.getTracks()) track.stop();
      mediaStream = null;
    }
    mediaRecorder = null;
    audioChunks = [];
  }

  async function start() {
    if (active) return;

    // Path 1: Native SpeechRecognition (instant streaming dictation)
    if (SpeechRecCtor) {
      try {
        const rec = new SpeechRecCtor();
        rec.lang = mapLocaleToBcp47(cb.lang);
        rec.continuous = true;
        rec.interimResults = true;
        let finalTranscript = "";

        rec.onstart = () => {
          active = true;
          cb.onStateChange("listening");
        };

        rec.onresult = (event: any) => {
          let interim = "";
          for (let i = event.resultIndex; i < event.results.length; i++) {
            const res = event.results[i];
            const piece = res[0]?.transcript || "";
            if (res.isFinal) {
              finalTranscript += piece;
            } else {
              interim += piece;
            }
          }
          cb.onInterim((finalTranscript + interim).trim());
        };

        rec.onerror = (event: any) => {
          const code = event?.error || "unknown";
          active = false;
          cb.onStateChange("idle");
          if (code === "not-allowed" || code === "service-not-allowed") {
            cb.onError("Microphone permission denied. Allow mic access in macOS System Settings → Privacy & Security.");
          } else if (code !== "aborted" && code !== "no-speech") {
            cb.onError(`Voice recognition error: ${code}`);
          }
        };

        rec.onend = () => {
          active = false;
          cb.onStateChange("idle");
          if (finalTranscript.trim()) {
            cb.onFinal(finalTranscript.trim());
          }
          recognition = null;
        };

        recognition = rec;
        rec.start();
        return;
      } catch (e) {
        recognition = null;
        // Fall through to MediaRecorder fallback
      }
    }

    // Path 2: MediaRecorder fallback (requires getUserMedia + transcribeBlob)
    if (typeof navigator !== "undefined" && navigator.mediaDevices?.getUserMedia && typeof MediaRecorder !== "undefined") {
      if (!cb.transcribeBlob) {
        cb.onError("Live SpeechRecognition is unavailable in this webview. Tip: press Fn twice for native macOS Dictation, or add an OpenAI key for Whisper.");
        return;
      }
      try {
        mediaStream = await navigator.mediaDevices.getUserMedia({ audio: true });
        audioChunks = [];
        const recorder = new MediaRecorder(mediaStream);
        recorder.ondataavailable = (e) => {
          if (e.data && e.data.size > 0) audioChunks.push(e.data);
        };
        recorder.onstop = async () => {
          const blob = new Blob(audioChunks, { type: recorder.mimeType || "audio/webm" });
          cleanupMedia();
          active = false;
          if (blob.size === 0) {
            cb.onStateChange("idle");
            return;
          }
          cb.onStateChange("transcribing");
          try {
            const text = await cb.transcribeBlob!(blob);
            if (text.trim()) cb.onFinal(text.trim());
          } catch (err) {
            cb.onError(`Transcription failed: ${String(err)}`);
          } finally {
            cb.onStateChange("idle");
          }
        };
        mediaRecorder = recorder;
        active = true;
        cb.onStateChange("listening");
        recorder.start();
        return;
      } catch (e) {
        cleanupMedia();
        cb.onStateChange("idle");
        cb.onError(`Microphone unavailable: ${String(e)}`);
        return;
      }
    }

    cb.onError("Voice input is not supported in this runtime. Tip: press Fn twice for native macOS Dictation.");
  }

  function stop() {
    if (recognition) {
      try {
        recognition.stop();
      } catch {}
      recognition = null;
    }
    if (mediaRecorder && mediaRecorder.state !== "inactive") {
      try {
        mediaRecorder.stop();
      } catch {}
    } else {
      cleanupMedia();
      active = false;
      cb.onStateChange("idle");
    }
  }

  function isSupported(): boolean {
    if (SpeechRecCtor) return true;
    return typeof navigator !== "undefined" && !!navigator.mediaDevices?.getUserMedia;
  }

  return { start, stop, isSupported };
}
