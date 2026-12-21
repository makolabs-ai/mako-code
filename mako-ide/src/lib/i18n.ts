import { createMemo } from "solid-js";
import { settings } from "../stores/settingsStore";

export type SupportedLocale = "en" | "zh-CN" | "ja" | "ko" | "es";

export const LANGUAGE_OPTIONS: { value: string; label: string }[] = [
  { value: "auto", label: "Auto (System)" },
  { value: "en", label: "English" },
  { value: "zh-CN", label: "简体中文" },
  { value: "ja", label: "日本語" },
  { value: "ko", label: "한국어" },
  { value: "es", label: "Español" },
];

const en = {
  // Common
  "common.save": "Save",
  "common.close": "Close",
  "common.cancel": "Cancel",
  "common.openFolder": "Open Folder",
  "common.openFolderEllipsis": "Open Folder…",
  "common.openFolderTitle": "Open project folder",

  // Settings Panel
  "settings.provider": "Provider",
  "settings.model": "Model",
  "settings.apiKey": "API Key",
  "settings.apiKeyPlaceholder": "Update API key...",
  "settings.keyConfigured": "Key configured",
  "settings.language": "Language",
  "settings.languageHint": "Desktop UI language (updates live)",
  "settings.inlineAi": "Inline AI Completions",
  "settings.inlineAiHint": "Ghost text as you type · Tab to accept",
  "settings.inlineAiDisable": "Disable inline AI",
  "settings.inlineAiEnable": "Enable inline AI",

  // Welcome / Editor Empty State
  "welcome.ready": "Ready to code",
  "welcome.subtitleReady": "Jump to any file, symbol, or launch an inline AI workflow.",
  "welcome.subtitleEmpty": "Open a repository or start an AI-assisted workspace.",
  "welcome.quickOpen": "Quick Open",
  "welcome.quickOpenHint": "⌘P · Files & symbols",
  "welcome.loadLocalProject": "Load local project",
  "welcome.searchCode": "Search Code",
  "welcome.searchCodeHint": "⌘⇧F · Find in files",

  // About Modal
  "about.description": "Native Rust code editor and AI agent by Mako Labs.",
  "about.github": "GitHub Repository",
  "about.reportIssue": "Report an Issue",

  // Command Palette
  "palette.about": "Help: About Mako Code",
  "palette.searchFiles": "Search files by name...",
  "palette.searchCommands": "Type a command...",

  // Terminal
  "terminal.launchMakoCli": "Launch Mako CLI agent in terminal",
} as const;

export type I18nKey = keyof typeof en;

const zhCN: Record<I18nKey, string> = {
  "common.save": "保存",
  "common.close": "关闭",
  "common.cancel": "取消",
  "common.openFolder": "打开文件夹",
  "common.openFolderEllipsis": "打开文件夹…",
  "common.openFolderTitle": "打开项目文件夹",

  "settings.provider": "模型服务商",
  "settings.model": "模型",
  "settings.apiKey": "API 密钥",
  "settings.apiKeyPlaceholder": "更新 API 密钥...",
  "settings.keyConfigured": "已配置密钥",
  "settings.language": "界面语言",
  "settings.languageHint": "桌面端界面语言（实时生效）",
  "settings.inlineAi": "行内 AI 补全",
  "settings.inlineAiHint": "输入时显示幽灵文本 · 按 Tab 接受",
  "settings.inlineAiDisable": "禁用行内 AI",
  "settings.inlineAiEnable": "启用行内 AI",

  "welcome.ready": "准备编码",
  "welcome.subtitleReady": "快速跳转到任意文件、符号，或启动行内 AI 工作流。",
  "welcome.subtitleEmpty": "打开代码仓库或启动 AI 辅助工作区。",
  "welcome.quickOpen": "快速打开",
  "welcome.quickOpenHint": "⌘P · 文件与符号",
  "welcome.loadLocalProject": "加载本地项目",
  "welcome.searchCode": "搜索代码",
  "welcome.searchCodeHint": "⌘⇧F · 在文件中查找",

  "about.description": "由 Mako Labs 打造的原生 Rust 代码编辑器与 AI 编程助手。",
  "about.github": "GitHub 仓库",
  "about.reportIssue": "反馈问题",

  "palette.about": "帮助：关于 Mako Code",
  "palette.searchFiles": "按名称搜索文件...",
  "palette.searchCommands": "输入命令...",

  "terminal.launchMakoCli": "在终端启动 Mako CLI 代理",
};

const ja: Record<I18nKey, string> = {
  "common.save": "保存",
  "common.close": "閉じる",
  "common.cancel": "キャンセル",
  "common.openFolder": "フォルダを開く",
  "common.openFolderEllipsis": "フォルダを開く…",
  "common.openFolderTitle": "プロジェクトフォルダを開く",

  "settings.provider": "プロバイダー",
  "settings.model": "モデル",
  "settings.apiKey": "API キー",
  "settings.apiKeyPlaceholder": "API キーを更新...",
  "settings.keyConfigured": "キー設定済み",
  "settings.language": "言語",
  "settings.languageHint": "デスクトップ UI の言語（即時反映）",
  "settings.inlineAi": "インライン AI 補完",
  "settings.inlineAiHint": "入力時にゴーストテキスト表示 · Tab で確定",
  "settings.inlineAiDisable": "インライン AI を無効化",
  "settings.inlineAiEnable": "インライン AI を有効化",

  "welcome.ready": "コーディングの準備完了",
  "welcome.subtitleReady": "ファイルやシンボルへ素早く移動し、インライン AI を起動します。",
  "welcome.subtitleEmpty": "リポジトリを開くか、AI ワークスペースを開始してください。",
  "welcome.quickOpen": "クイックオープン",
  "welcome.quickOpenHint": "⌘P · ファイルとシンボル",
  "welcome.loadLocalProject": "ローカルプロジェクトを開く",
  "welcome.searchCode": "コード検索",
  "welcome.searchCodeHint": "⌘⇧F · ファイル内検索",

  "about.description": "Mako Labs によるネイティブ Rust コードエディタ & AI エージェント。",
  "about.github": "GitHub リポジトリ",
  "about.reportIssue": "問題を報告",

  "palette.about": "ヘルプ: Mako Code について",
  "palette.searchFiles": "ファイル名で検索...",
  "palette.searchCommands": "コマンドを入力...",

  "terminal.launchMakoCli": "ターミナルで Mako CLI エージェントを起動",
};

const ko: Record<I18nKey, string> = {
  "common.save": "저장",
  "common.close": "닫기",
  "common.cancel": "취소",
  "common.openFolder": "폴더 열기",
  "common.openFolderEllipsis": "폴더 열기…",
  "common.openFolderTitle": "프로젝트 폴더 열기",

  "settings.provider": "제공자",
  "settings.model": "모델",
  "settings.apiKey": "API 키",
  "settings.apiKeyPlaceholder": "API 키 업데이트...",
  "settings.keyConfigured": "키 설정됨",
  "settings.language": "언어",
  "settings.languageHint": "데스크톱 UI 언어 (즉시 적용)",
  "settings.inlineAi": "인라인 AI 자동완성",
  "settings.inlineAiHint": "입력 중 고스트 텍스트 표시 · Tab 으로 수락",
  "settings.inlineAiDisable": "인라인 AI 끄기",
  "settings.inlineAiEnable": "인라인 AI 켜기",

  "welcome.ready": "코딩 준비 완료",
  "welcome.subtitleReady": "파일이나 심볼로 이동하거나 인라인 AI 워크플로를 실행하세요.",
  "welcome.subtitleEmpty": "저장소를 열거나 AI 지원 작업 공간을 시작하세요.",
  "welcome.quickOpen": "빠른 열기",
  "welcome.quickOpenHint": "⌘P · 파일 및 심볼",
  "welcome.loadLocalProject": "로컬 프로젝트 열기",
  "welcome.searchCode": "코드 검색",
  "welcome.searchCodeHint": "⌘⇧F · 파일에서 찾기",

  "about.description": "Mako Labs 의 네이티브 Rust 코드 에디터 및 AI 에이전트.",
  "about.github": "GitHub 저장소",
  "about.reportIssue": "문제 보고",

  "palette.about": "도움말: Mako Code 정보",
  "palette.searchFiles": "파일 이름으로 검색...",
  "palette.searchCommands": "명령어 입력...",

  "terminal.launchMakoCli": "터미널에서 Mako CLI 에이전트 실행",
};

const es: Record<I18nKey, string> = {
  "common.save": "Guardar",
  "common.close": "Cerrar",
  "common.cancel": "Cancelar",
  "common.openFolder": "Abrir carpeta",
  "common.openFolderEllipsis": "Abrir carpeta…",
  "common.openFolderTitle": "Abrir carpeta del proyecto",

  "settings.provider": "Proveedor",
  "settings.model": "Modelo",
  "settings.apiKey": "Clave API",
  "settings.apiKeyPlaceholder": "Actualizar clave API...",
  "settings.keyConfigured": "Clave configurada",
  "settings.language": "Idioma",
  "settings.languageHint": "Idioma de la interfaz (en vivo)",
  "settings.inlineAi": "Autocompletado AI en línea",
  "settings.inlineAiHint": "Texto fantasma al escribir · Tab para aceptar",
  "settings.inlineAiDisable": "Desactivar AI en línea",
  "settings.inlineAiEnable": "Activar AI en línea",

  "welcome.ready": "Listo para programar",
  "welcome.subtitleReady": "Salta a cualquier archivo, símbolo o inicia un flujo de AI en línea.",
  "welcome.subtitleEmpty": "Abre un repositorio o inicia un espacio de trabajo asistido por AI.",
  "welcome.quickOpen": "Apertura rápida",
  "welcome.quickOpenHint": "⌘P · Archivos y símbolos",
  "welcome.loadLocalProject": "Cargar proyecto local",
  "welcome.searchCode": "Buscar código",
  "welcome.searchCodeHint": "⌘⇧F · Buscar en archivos",

  "about.description": "Editor de código nativo en Rust y agente AI de Mako Labs.",
  "about.github": "Repositorio en GitHub",
  "about.reportIssue": "Reportar un problema",

  "palette.about": "Ayuda: Acerca de Mako Code",
  "palette.searchFiles": "Buscar archivos por nombre...",
  "palette.searchCommands": "Escribe un comando...",

  "terminal.launchMakoCli": "Iniciar agente Mako CLI en terminal",
};

const DICTIONARIES: Record<SupportedLocale, Record<I18nKey, string>> = {
  en,
  "zh-CN": zhCN,
  ja,
  ko,
  es,
};

export function resolveLocale(raw?: string): SupportedLocale {
  const pref = (raw || "auto").trim().toLowerCase();
  const candidate =
    pref === "auto"
      ? (typeof navigator !== "undefined" ? navigator.language : "en").toLowerCase()
      : pref;

  if (candidate.startsWith("zh")) return "zh-CN";
  if (candidate.startsWith("ja")) return "ja";
  if (candidate.startsWith("ko")) return "ko";
  if (candidate.startsWith("es")) return "es";
  return "en";
}

export const activeLocale = createMemo<SupportedLocale>(() =>
  resolveLocale(settings().language)
);

export function t(key: I18nKey): string {
  const dict = DICTIONARIES[activeLocale()] || en;
  return dict[key] ?? en[key] ?? key;
}
