import { describe, it, expect } from "vitest";
import { resolveLocale, LANGUAGE_OPTIONS } from "../i18n";

describe("i18n locale resolution", () => {
  it("resolves explicit locales", () => {
    expect(resolveLocale("en")).toBe("en");
    expect(resolveLocale("zh-CN")).toBe("zh-CN");
    expect(resolveLocale("zh")).toBe("zh-CN");
    expect(resolveLocale("ja")).toBe("ja");
    expect(resolveLocale("ko-KR")).toBe("ko");
    expect(resolveLocale("es-MX")).toBe("es");
  });

  it("falls back to English for unsupported locales", () => {
    expect(resolveLocale("fr-FR")).toBe("en");
    expect(resolveLocale("de")).toBe("en");
  });

  it("exposes Auto + 5 desktop locales", () => {
    expect(LANGUAGE_OPTIONS.length).toBe(6);
    expect(LANGUAGE_OPTIONS[0].value).toBe("auto");
  });
});
