import { describe, expect, it } from "vitest";
import { middleEllipsis } from "./ellipsis";

const length = (text: string) => Array.from(text).length;

describe("middleEllipsis", () => {
  it("keeps labels that fit and handles widths smaller than the ellipsis", () => {
    expect(middleEllipsis("file.zip", 8, length)).toBe("file.zip");
    expect(middleEllipsis("file.zip", 0, length)).toBe("");
    expect(middleEllipsis("file.zip", 1, length)).toBe("…");
  });
  it("preserves the beginning and extension instead of cutting off the end", () => {
    expect(middleEllipsis("project-release-backup.zip", 13, length)).toBe("projec…up.zip");
    expect(middleEllipsis("project-release-backup.zip", 7, length)).toBe("pr….zip");
  });
  it("uses measured widths for mixed CJK and Latin text", () => {
    const measure = (text: string) =>
      Array.from(text).reduce((sum, char) => sum + (/[^\x00-\x7f]/.test(char) ? 2 : 1), 0);
    const label = middleEllipsis("项目年度归档备份2026.zip", 16, measure);
    expect(label).toMatch(/^项.*….*\.zip$/);
    expect(measure(label)).toBeLessThanOrEqual(16);
  });
  it("does not split joined emoji or combining marks", () => {
    const segmenter = new Intl.Segmenter(undefined, { granularity: "grapheme" });
    const measure = (text: string) => Array.from(segmenter.segment(text)).length;
    expect(middleEllipsis("👨‍👩‍👧‍👦e\u0301longfilename.zip", 10, measure)).toBe("👨‍👩‍👧‍👦e\u0301lon….zip");
  });
});
