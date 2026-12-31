import { useCallback, useDeferredValue, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open, save } from "@tauri-apps/plugin-dialog";
import {
  CheckSquare,
  Copy,
  Download,
  FileCode2,
  FolderOpen,
  Image as ImageIcon,
  Loader2,
  Music2,
  Package,
  RefreshCw,
  Search,
  Square,
  X,
} from "lucide-react";
import { SongRow } from "./SongRow";
import type {
  ChartDetailResponse,
  ChartSummary,
  ExportBatchResult,
  ExportOptions,
  ScanResponse,
} from "./types";

type TabKey = "bms" | "raw" | "wav" | "export";

const RESERVED_DEVICE_STEM_RE = /^(CON|PRN|AUX|NUL|CONIN\$|CONOUT\$|(COM|LPT)[1-9¹²³])$/i;
const MAX_EXPORT_RESULT_ROWS = 200;
const DETAIL_REPEAT_DEBOUNCE_MS = 120;

function sanitizeDefaultFileName(name: string): string {
  let cleaned = name.replace(/[<>:"/\\|?*\x00-\x1f\x7f]/g, "_");
  const chars = Array.from(cleaned);
  if (chars.length > 120) {
    cleaned = chars.slice(0, 120).join("");
  }
  cleaned = cleaned.trim().replace(/[. ]+$/, "");
  if (!cleaned) {
    return "chart";
  }
  const dotIdx = cleaned.indexOf(".");
  const stem = (dotIdx >= 0 ? cleaned.slice(0, dotIdx) : cleaned).trimEnd();
  if (RESERVED_DEVICE_STEM_RE.test(stem)) {
    const insertAt = dotIdx >= 0 ? dotIdx : cleaned.length;
    cleaned = `${cleaned.slice(0, insertAt)}_${cleaned.slice(insertAt)}`;
  }
  return cleaned;
}

export default function App() {
  const [gameRoot, setGameRoot] = useState("");
  const [scanData, setScanData] = useState<ScanResponse | null>(null);
  const [scanning, setScanning] = useState(false);

  const [query, setQuery] = useState("");
  const [groupFilter, setGroupFilter] = useState("ALL");
  const [coverFilter, setCoverFilter] = useState<"ALL" | "WITH" | "WITHOUT">("ALL");

  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [checkedIds, setCheckedIds] = useState<Set<string>>(new Set());

  const [detail, setDetail] = useState<ChartDetailResponse | null>(null);
  const [loadingDetail, setLoadingDetail] = useState(false);
  const [activeTab, setActiveTab] = useState<TabKey>("bms");

  const [exportOptions, setExportOptions] = useState<ExportOptions>({
    includeBms: true,
    includeRawScore: true,
    includeCover: true,
  });
  const [exportOutDir, setExportOutDir] = useState("");
  const [exporting, setExporting] = useState(false);
  const [exportProgress, setExportProgress] = useState<{ done: number; total: number } | null>(null);
  const [savingFile, setSavingFile] = useState(false);
  const [exportResult, setExportResult] = useState<ExportBatchResult | null>(null);

  const [status, setStatus] = useState("초기화 중...");
  const scanReqIdRef = useRef(0);
  const detailReqIdRef = useRef(0);
  const detailTimerRef = useRef<number | null>(null);
  const exportingRef = useRef(false);
  const savingRef = useRef(false);
  const scrollRafRef = useRef<number | null>(null);
  const songListRef = useRef<HTMLDivElement | null>(null);
  const filteredChartsRef = useRef<ChartSummary[]>([]);
  const selectedIdRef = useRef<string | null>(null);
  const deferredQuery = useDeferredValue(query);

  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | undefined;
    listen<{ done: number; total: number }>("export-progress", (ev) => {
      if (!active || !exportingRef.current) return;
      const { done, total } = ev.payload;
      setExportProgress({ done, total });
      setStatus(`추출 중... (${done}/${total})`);
    })
      .then((fn) => {
        if (active) unlisten = fn;
        else fn();
      })
      .catch(() => {});
    return () => {
      active = false;
      unlisten?.();
      scanReqIdRef.current += 1;
      detailReqIdRef.current += 1;
      if (detailTimerRef.current !== null) {
        window.clearTimeout(detailTimerRef.current);
        detailTimerRef.current = null;
      }
    };
  }, []);

  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const defPath = await invoke<string>("get_default_path");
        if (cancelled) return;
        setGameRoot(defPath);
        await runScan(defPath);
      } catch (e) {
        if (!cancelled) {
          setStatus(`초기화 오류: ${String(e)}`);
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  async function runScan(targetPath?: string) {
    if (exportingRef.current) return;
    const reqId = ++scanReqIdRef.current;
    detailReqIdRef.current += 1;
    if (detailTimerRef.current !== null) {
      window.clearTimeout(detailTimerRef.current);
      detailTimerRef.current = null;
    }
    setLoadingDetail(false);
    const pathToUse = (targetPath ?? gameRoot).trim();
    setScanning(true);
    setStatus("게임 에셋 병렬 스캔 중...");
    try {
      const res = await invoke<ScanResponse>("scan_library", {
        path: pathToUse || null,
      });
      if (scanReqIdRef.current !== reqId) return;
      setScanData(res);
      setGameRoot(res.gameRoot);
      setCheckedIds(new Set());
      setGroupFilter((prev) =>
        prev === "ALL" || res.charts.some((c) => c.stageGroup === prev) ? prev : "ALL"
      );
      setStatus(
        `${res.totalCharts}개 채보 스캔 완료 (커버 ${res.withCoverCount}개, ${res.durationMs}ms)`
      );
      if (res.charts.length > 0) {
        selectChart(res.charts[0].id);
      } else {
        setSelectedId(null);
        setDetail(null);
        setLoadingDetail(false);
      }
    } catch (e) {
      if (scanReqIdRef.current !== reqId) return;
      setStatus(`스캔 실패: ${String(e)}`);
    } finally {
      if (scanReqIdRef.current === reqId) {
        setScanning(false);
      }
    }
  }

  async function handlePickGameFolder() {
    if (exportingRef.current || scanning) return;
    try {
      const picked = await open({
        directory: true,
        multiple: false,
        title: "PastelParade 설치 폴더 선택",
        defaultPath: gameRoot || undefined,
      });
      if (typeof picked === "string" && picked) {
        setGameRoot(picked);
        await runScan(picked);
      }
    } catch (e) {
      setStatus(`폴더 선택 실패: ${String(e)}`);
    }
  }

  const selectChart = useCallback(async (id: string, deferLoad = false) => {
    const reqId = ++detailReqIdRef.current;
    if (detailTimerRef.current !== null) {
      window.clearTimeout(detailTimerRef.current);
      detailTimerRef.current = null;
    }
    setSelectedId(id);
    setDetail(null);
    setLoadingDetail(true);
    setStatus(`${id} 로드 중...`);
    const runFetch = async () => {
      try {
        const res = await invoke<ChartDetailResponse>("load_chart_detail", { id });
        if (detailReqIdRef.current !== reqId) return;
        setDetail(res);
        setStatus(
          `${res.name} 로드 완료 (마디 ${res.measureCount}, 노트 ${res.noteCount}, ${res.loadMs}ms)`
        );
      } catch (e) {
        if (detailReqIdRef.current !== reqId) return;
        setDetail(null);
        setStatus(`채보 로드 실패: ${String(e)}`);
      } finally {
        if (detailReqIdRef.current === reqId) {
          setLoadingDetail(false);
        }
      }
    };
    if (deferLoad) {
      detailTimerRef.current = window.setTimeout(() => {
        detailTimerRef.current = null;
        void runFetch();
      }, DETAIL_REPEAT_DEBOUNCE_MS);
      return;
    }
    await runFetch();
  }, []);

  const stageGroups = useMemo(() => {
    if (!scanData) return [];
    const set = new Set<string>();
    for (const c of scanData.charts) {
      set.add(c.stageGroup);
    }
    return Array.from(set).sort();
  }, [scanData]);

  const searchBlobs = useMemo(() => {
    const map = new Map<string, string>();
    for (const c of scanData?.charts ?? []) {
      const blob = [
        c.name,
        c.row.title,
        c.row.artist ?? "",
        c.sourceFile,
        c.coverName ?? "",
      ]
        .join(" ")
        .normalize("NFC")
        .toLowerCase();
      map.set(c.id, blob);
    }
    return map;
  }, [scanData]);

  const filteredCharts = useMemo<ChartSummary[]>(() => {
    if (!scanData) return [];
    const tokens = deferredQuery
      .normalize("NFC")
      .trim()
      .toLowerCase()
      .split(/\s+/)
      .filter(Boolean);
    return scanData.charts.filter((c) => {
      if (groupFilter !== "ALL" && c.stageGroup !== groupFilter) return false;
      if (coverFilter === "WITH" && !c.hasCover) return false;
      if (coverFilter === "WITHOUT" && c.hasCover) return false;
      if (tokens.length === 0) return true;
      const blob = searchBlobs.get(c.id) ?? "";
      return tokens.every((t) => blob.includes(t));
    });
  }, [scanData, searchBlobs, deferredQuery, groupFilter, coverFilter]);

  filteredChartsRef.current = filteredCharts;
  selectedIdRef.current = selectedId;

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== "ArrowUp" && e.key !== "ArrowDown") return;
      if (e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
      const target = e.target as HTMLElement | null;
      const active = document.activeElement as HTMLElement | null;
      for (const el of [target, active]) {
        if (!el) continue;
        const tag = el.tagName;
        if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || el.isContentEditable) {
          return;
        }
      }
      const list = filteredChartsRef.current;
      if (list.length === 0) return;
      const curIdx = list.findIndex((c) => c.id === selectedIdRef.current);
      const nextIdx =
        e.key === "ArrowDown"
          ? curIdx === -1 ? 0 : Math.min(curIdx + 1, list.length - 1)
          : curIdx === -1 ? 0 : Math.max(curIdx - 1, 0);
      const next = list[nextIdx];
      if (!next) return;
      e.preventDefault();
      if (next.id !== selectedIdRef.current) {
        void selectChart(next.id, e.repeat);
      }
      if (scrollRafRef.current !== null) {
        cancelAnimationFrame(scrollRafRef.current);
      }
      scrollRafRef.current = requestAnimationFrame(() => {
        scrollRafRef.current = null;
        const rowEl = songListRef.current?.querySelector<HTMLElement>(
          `[data-song-id="${CSS.escape(next.id)}"]`,
        );
        rowEl?.scrollIntoView({ block: "nearest" });
      });
    };
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      if (scrollRafRef.current !== null) {
        cancelAnimationFrame(scrollRafRef.current);
        scrollRafRef.current = null;
      }
    };
  }, [selectChart]);

  const activeDetail = detail && detail.id === selectedId ? detail : null;
  const deferredBmsText = useDeferredValue(
    activeDetail?.bmsText ?? "좌측 목록에서 채보를 선택하면 BMS가 표시됩니다.",
  );
  const deferredRawScoreText = useDeferredValue(
    activeDetail?.rawScoreText ?? "채보를 선택하세요.",
  );

  // 스테이지 제목 - 노래 제목 - 채보 이름
  const detailTitle = useMemo(() => {
    if (!activeDetail) return "";
    const row = scanData?.charts.find((c) => c.id === activeDetail.id)?.row;
    return [...new Set([row?.title, row?.artist, activeDetail.name])].filter(Boolean).join(" - ");
  }, [activeDetail, scanData]);

  const exportResultView = useMemo(() => {
    if (!exportResult) return { rows: [], hidden: 0, total: 0 };
    const failed = exportResult.results.filter((r) => !r.ok);
    const ok = exportResult.results.filter((r) => r.ok);
    const ordered = [...failed, ...ok];
    return {
      rows: ordered.slice(0, MAX_EXPORT_RESULT_ROWS),
      hidden: Math.max(0, ordered.length - MAX_EXPORT_RESULT_ROWS),
      total: ordered.length,
    };
  }, [exportResult]);

  const toggleCheck = useCallback((id: string) => {
    setCheckedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }, []);

  function toggleAllFiltered() {
    const allChecked =
      filteredCharts.length > 0 && filteredCharts.every((c) => checkedIds.has(c.id));
    setCheckedIds((prev) => {
      const next = new Set(prev);
      if (allChecked) {
        for (const c of filteredCharts) next.delete(c.id);
      } else {
        for (const c of filteredCharts) next.add(c.id);
      }
      return next;
    });
  }

  async function copyText(text: string, label: string) {
    try {
      await navigator.clipboard.writeText(text);
      setStatus(`${label} 텍스트를 클립보드에 복사했습니다.`);
    } catch (e) {
      setStatus(`복사 실패: ${String(e)}`);
    }
  }

  async function saveSingleText(defaultFileName: string, ext: string, content: string) {
    if (savingRef.current || savingFile) return;
    savingRef.current = true;
    setSavingFile(true);
    try {
      const path = await save({
        title: `${defaultFileName} 저장`,
        defaultPath: defaultFileName,
        filters: [{ name: ext.toUpperCase(), extensions: [ext] }],
      });
      if (!path) return;
      const bytes = await invoke<number>("save_text_file", { path, content });
      setStatus(`저장 완료: ${path} (${bytes.toLocaleString()} bytes)`);
    } catch (e) {
      setStatus(`저장 실패: ${String(e)}`);
    } finally {
      savingRef.current = false;
      setSavingFile(false);
    }
  }

  const noExportOption =
    !exportOptions.includeBms &&
    !exportOptions.includeRawScore &&
    !exportOptions.includeCover;

  async function runExport(ids: string[]) {
    if (exporting || exportingRef.current || scanning || ids.length === 0) return;
    if (noExportOption) {
      setStatus("추출할 항목을 하나 이상 선택하세요.");
      return;
    }
    exportingRef.current = true;
    let outDir = exportOutDir.trim();
    if (!outDir) {
      try {
        const picked = await open({
          directory: true,
          multiple: false,
          title: "추출할 상위 폴더 선택",
        });
        if (typeof picked !== "string" || !picked) {
          exportingRef.current = false;
          return;
        }
        outDir = picked;
        setExportOutDir(picked);
      } catch (e) {
        exportingRef.current = false;
        setStatus(`출력 폴더 선택 실패: ${String(e)}`);
        return;
      }
    }

    setExporting(true);
    setExportProgress({ done: 0, total: ids.length });
    setActiveTab("export");
    setStatus(`${ids.length}개 채보 병렬 추출 중... (0/${ids.length})`);
    try {
      const res = await invoke<ExportBatchResult>("export_charts", {
        ids,
        outputDir: outDir,
        options: exportOptions,
      });
      setExportResult(res);
      setStatus(
        `추출 완료: 성공 ${res.succeeded} / 실패 ${res.failed} (${res.durationMs}ms)`
      );
    } catch (e) {
      setStatus(`추출 실패: ${String(e)}`);
    } finally {
      exportingRef.current = false;
      setExporting(false);
      setExportProgress(null);
    }
  }

  async function handlePickExportFolder() {
    try {
      const picked = await open({
        directory: true,
        multiple: false,
        title: "추출 출력 폴더 선택",
        defaultPath: exportOutDir || undefined,
      });
      if (typeof picked === "string" && picked) {
        setExportOutDir(picked);
      }
    } catch (e) {
      setStatus(`출력 폴더 선택 실패: ${String(e)}`);
    }
  }

  async function handleOpenFolder(path: string) {
    try {
      await invoke("open_folder", { path });
    } catch (e) {
      setStatus(`폴더 열기 실패: ${String(e)}`);
    }
  }

  const allFilteredChecked =
    filteredCharts.length > 0 && filteredCharts.every((c) => checkedIds.has(c.id));

  return (
    <div className="app-shell">
      <header className="topbar">
        <div className="brand">
          <Music2 size={18} color="#f472b6" />
          <span className="brand-title">Pastel☆Parade BMS Viewer RS</span>
          <span className="brand-pill">Tauri v2 · Rust · Unity 6</span>
        </div>

        <div className="path-bar">
          <input
            className="text-input"
            value={gameRoot}
            onChange={(e) => setGameRoot(e.target.value)}
            placeholder="PastelParade 설치 폴더 경로"
          />
          <button className="btn" onClick={handlePickGameFolder} disabled={scanning || exporting}>
            <FolderOpen size={14} /> 폴더
          </button>
          <button
            className="btn btn-primary"
            onClick={() => runScan()}
            disabled={scanning || exporting}
          >
            {scanning ? <Loader2 size={14} className="spin" /> : <RefreshCw size={14} />}
            스캔
          </button>
        </div>
      </header>

      <main className="workspace">
        {/* 좌측 채보 목록 */}
        <section className="left-pane">
          <div className="left-controls">
            <div className="search-row">
              <div className="search-box">
                <Search size={14} color="#8b9bb4" />
                <input
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Escape" && query) {
                      e.preventDefault();
                      setQuery("");
                    }
                  }}
                  placeholder="제목, 노래, 채보명, 파일명 검색..."
                />
                {query && (
                  <button
                    type="button"
                    aria-label="검색어 지우기"
                    title="검색어 지우기 (Esc)"
                    onClick={() => setQuery("")}
                    style={{
                      display: "inline-flex",
                      alignItems: "center",
                      background: "transparent",
                      border: "none",
                      color: "#8b9bb4",
                      cursor: "pointer",
                      padding: 2,
                    }}
                  >
                    <X size={13} />
                  </button>
                )}
              </div>
              <select
                className="select"
                value={coverFilter}
                onChange={(e) =>
                  setCoverFilter(e.target.value as "ALL" | "WITH" | "WITHOUT")
                }
              >
                <option value="ALL">커버 전체</option>
                <option value="WITH">커버 있음</option>
                <option value="WITHOUT">커버 없음</option>
              </select>
            </div>

            <div className="cat-pills">
              <button
                className={`pill ${groupFilter === "ALL" ? "active" : ""}`}
                onClick={() => setGroupFilter("ALL")}
              >
                전체 ({scanData?.totalCharts ?? 0})
              </button>
              {stageGroups.map((g) => (
                <button
                  key={g}
                  className={`pill ${groupFilter === g ? "active" : ""}`}
                  onClick={() => setGroupFilter(g)}
                >
                  {g}
                </button>
              ))}
            </div>

            <div className="bulk-row">
              <button
                className="btn"
                style={{ padding: "4px 8px", fontSize: "11px" }}
                onClick={toggleAllFiltered}
                disabled={filteredCharts.length === 0}
              >
                {allFilteredChecked ? <CheckSquare size={13} /> : <Square size={13} />}
                필터 전체 {allFilteredChecked ? "해제" : "선택"} ({filteredCharts.length})
              </button>

              <button
                className="btn btn-sky"
                style={{ padding: "4px 9px", fontSize: "11px" }}
                disabled={checkedIds.size === 0 || exporting || scanning || noExportOption}
                onClick={() => runExport(Array.from(checkedIds))}
              >
                <Package size={13} /> 선택 추출 ({checkedIds.size})
              </button>
            </div>
          </div>

          <div className="song-list" role="listbox" aria-label="채보 목록" ref={songListRef}>
            {filteredCharts.map((c) => (
              <SongRow
                key={c.id}
                id={c.id}
                row={c.row}
                selected={selectedId === c.id}
                checked={checkedIds.has(c.id)}
                onSelectId={selectChart}
                onCheckId={toggleCheck}
              />
            ))}
            {filteredCharts.length === 0 && (
              <div style={{ padding: 24, textAlign: "center", color: "#8b9bb4" }}>
                {scanning ? "스캔 중..." : "표시할 채보가 없습니다."}
              </div>
            )}
          </div>
        </section>

        {/* 우측 상세/뷰어 */}
        <section className="right-pane">
          <div className="detail-header">
            <div className="cover-box">
              {activeDetail?.coverDataUrl ? (
                <img src={activeDetail.coverDataUrl} alt={activeDetail.coverName ?? activeDetail.name} />
              ) : (
                <span style={{ display: "flex", alignItems: "center", gap: 4 }}>
                  <ImageIcon size={14} /> 커버 없음
                </span>
              )}
            </div>

            <div className="detail-info">
              <div className="detail-title">
                {activeDetail ? detailTitle : "채보를 선택하세요"}
                {loadingDetail && (
                  <Loader2
                    size={14}
                    className="spin"
                    style={{ marginLeft: 8, verticalAlign: "middle" }}
                  />
                )}
              </div>
              {activeDetail && (
                <div className="detail-sub">
                  <span>출처: {activeDetail.sourceFile}</span>
                  <span>BPM: {activeDetail.bpm}</span>
                  <span>마디: {activeDetail.measureCount}</span>
                  <span>노트: {activeDetail.noteCount}</span>
                  <span>
                    커버: {activeDetail.coverName ?? "없음"}
                    {activeDetail.coverWidth && activeDetail.coverHeight
                      ? ` (${activeDetail.coverWidth}×${activeDetail.coverHeight})`
                      : ""}
                  </span>
                  {Object.entries(activeDetail.channelCounts).map(([ch, cnt]) => (
                    <span key={ch} className="badge badge-ch">
                      CH {ch}: {cnt}
                    </span>
                  ))}
                </div>
              )}
            </div>

            <button
              className="btn btn-primary"
              disabled={!activeDetail || loadingDetail || exporting || scanning || noExportOption}
              onClick={() => activeDetail && runExport([activeDetail.id])}
            >
              <Package size={14} /> 패키지 추출
            </button>
          </div>

          <div className="tab-bar">
            <div className="tabs">
              <button
                className={`tab-btn ${activeTab === "bms" ? "active" : ""}`}
                onClick={() => setActiveTab("bms")}
              >
                BMS 뷰어
              </button>
              <button
                className={`tab-btn ${activeTab === "raw" ? "active" : ""}`}
                onClick={() => setActiveTab("raw")}
              >
                원본 score.txt
              </button>
              <button
                className={`tab-btn ${activeTab === "wav" ? "active" : ""}`}
                onClick={() => setActiveTab("wav")}
              >
                WAV 매핑 ({activeDetail?.wavMappings.length ?? 0})
              </button>
              <button
                className={`tab-btn ${activeTab === "export" ? "active" : ""}`}
                onClick={() => setActiveTab("export")}
              >
                일괄 추출
              </button>
            </div>
          </div>

          <div className="tab-body">
            {activeTab === "bms" && (
              <>
                <div className="diff-bar">
                  <span style={{ color: "#8b9bb4", fontSize: 12 }}>
                    프로필: <code>pastel_parade</code> · 채널 11(좌/기본) / 14(우/보조) /
                    18(연출·종료)
                  </span>
                  <div style={{ display: "flex", gap: 6 }}>
                    <button
                      className="btn"
                      disabled={!activeDetail || loadingDetail}
                      onClick={() => activeDetail && copyText(activeDetail.bmsText, "BMS")}
                    >
                      <Copy size={13} /> 복사
                    </button>
                    <button
                      className="btn btn-sky"
                      disabled={!activeDetail || loadingDetail || exporting || savingFile}
                      onClick={() =>
                        activeDetail &&
                        saveSingleText(
                          `${sanitizeDefaultFileName(activeDetail.name)}.bms`,
                          "bms",
                          activeDetail.bmsText
                        )
                      }
                    >
                      <Download size={13} /> .bms 저장
                    </button>
                  </div>
                </div>
                {activeDetail && activeDetail.bmsWarnings.length > 0 && (
                  <div className="notice-box">{activeDetail.bmsWarnings.join("\n")}</div>
                )}
                <pre className="bms-viewer">
                  {loadingDetail ? "채보 불러오는 중..." : deferredBmsText}
                </pre>
              </>
            )}

            {activeTab === "raw" && (
              <>
                <div className="diff-bar">
                  <span style={{ color: "#8b9bb4", fontSize: 12 }}>
                    원본 MornBeatScore 텍스트 ({activeDetail?.rawScoreText.length ?? 0} chars)
                  </span>
                  <div style={{ display: "flex", gap: 6 }}>
                    <button
                      className="btn"
                      disabled={!activeDetail || loadingDetail}
                      onClick={() => activeDetail && copyText(activeDetail.rawScoreText, "원본 score.txt")}
                    >
                      <Copy size={13} /> 복사
                    </button>
                    <button
                      className="btn btn-sky"
                      disabled={!activeDetail || loadingDetail || exporting || savingFile}
                      onClick={() =>
                        activeDetail &&
                        saveSingleText(
                          `${sanitizeDefaultFileName(activeDetail.name)}.txt`,
                          "txt",
                          activeDetail.rawScoreText
                        )
                      }
                    >
                      <FileCode2 size={13} /> .txt 저장
                    </button>
                  </div>
                </div>
                <pre className="bms-viewer">
                  {loadingDetail ? "원본 채보 불러오는 중..." : deferredRawScoreText}
                </pre>
              </>
            )}

            {activeTab === "wav" && (
              <div className="settings-card">
                <table className="wav-table">
                  <thead>
                    <tr>
                      <th>코드</th>
                      <th>액션 문자</th>
                      <th>채널</th>
                      <th>매핑 파일명</th>
                      <th>출현 횟수</th>
                    </tr>
                  </thead>
                  <tbody>
                    {(activeDetail?.wavMappings ?? []).map((w) => (
                      <tr key={w.code}>
                        <td>
                          <code>#WAV{w.code}</code>
                        </td>
                        <td>
                          <code>{w.actionChar}</code>
                        </td>
                        <td>
                          <span className="badge badge-ch">CH {w.channel}</span>
                        </td>
                        <td>{w.filename}</td>
                        <td>{w.count.toLocaleString()}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}

            {activeTab === "export" && (
              <>
                <div className="settings-card">
                  <div style={{ fontWeight: 600 }}>추출 옵션</div>
                  <div className="check-grid">
                    <label className="check-label">
                      <input
                        type="checkbox"
                        checked={exportOptions.includeBms}
                        onChange={(e) =>
                          setExportOptions((o) => ({ ...o, includeBms: e.target.checked }))
                        }
                      />
                      BMS 파일 (&lt;Name&gt;.bms)
                    </label>
                    <label className="check-label">
                      <input
                        type="checkbox"
                        checked={exportOptions.includeRawScore}
                        onChange={(e) =>
                          setExportOptions((o) => ({
                            ...o,
                            includeRawScore: e.target.checked,
                          }))
                        }
                      />
                      원본 채보 (score.txt)
                    </label>
                    <label className="check-label">
                      <input
                        type="checkbox"
                        checked={exportOptions.includeCover}
                        onChange={(e) =>
                          setExportOptions((o) => ({
                            ...o,
                            includeCover: e.target.checked,
                          }))
                        }
                      />
                      커버 썸네일 (cover.png)
                    </label>
                  </div>

                  <div className="search-row">
                    <input
                      className="text-input"
                      value={exportOutDir}
                      onChange={(e) => setExportOutDir(e.target.value)}
                      placeholder="출력 상위 폴더 경로 (비워두면 추출 시 선택)"
                    />
                    <button className="btn" onClick={handlePickExportFolder}>
                      <FolderOpen size={14} /> 폴더 선택
                    </button>
                    {exportOutDir && (
                      <button
                        className="btn"
                        onClick={() => handleOpenFolder(exportOutDir)}
                      >
                        열기
                      </button>
                    )}
                    <button
                      className="btn btn-primary"
                      disabled={exporting || scanning || checkedIds.size === 0 || noExportOption}
                      onClick={() => runExport(Array.from(checkedIds))}
                    >
                      {exporting ? (
                        <Loader2 size={14} className="spin" />
                      ) : (
                        <Package size={14} />
                      )}
                      {exporting && exportProgress
                        ? `추출 중... (${exportProgress.done}/${exportProgress.total})`
                        : `선택 항목 추출 (${checkedIds.size})`}
                    </button>
                  </div>
                </div>

                {exportResult && (
                  <div className="settings-card">
                    <div className="diff-bar">
                      <strong>
                        최근 추출 결과: 성공 {exportResult.succeeded} / 실패{" "}
                        {exportResult.failed} ({exportResult.durationMs}ms)
                      </strong>
                    </div>
                    <table className="wav-table">
                      <thead>
                        <tr>
                          <th>채보명</th>
                          <th>상태</th>
                          <th>생성 파일</th>
                          <th>경로</th>
                        </tr>
                      </thead>
                      <tbody>
                        {exportResultView.rows.map((r, idx) => (
                          <tr key={`${r.id}-${idx}`}>
                            <td>{r.name}</td>
                            <td>
                              <span
                                className={`badge ${r.ok ? "badge-cover" : "badge-nocover"}`}
                                style={
                                  !r.ok
                                    ? { background: "var(--red-bg)", color: "var(--red)" }
                                    : undefined
                                }
                              >
                                {r.ok ? "성공" : "실패"}
                              </span>
                            </td>
                            <td>
                              {r.ok
                                ? r.filesWritten.join(", ") +
                                  (r.warnings.length > 0 ? ` (경고: ${r.warnings.join("; ")})` : "")
                                : r.error ?? "알 수 없는 오류"}
                            </td>
                            <td>
                              {r.ok && (
                                <button
                                  className="btn"
                                  style={{ padding: "3px 7px", fontSize: 11 }}
                                  onClick={() => handleOpenFolder(r.outDir)}
                                >
                                  폴더 열기
                                </button>
                              )}
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                    {exportResultView.hidden > 0 && (
                      <div style={{ fontSize: 11, color: "#8b9bb4", marginTop: 6 }}>
                        전체 {exportResultView.total}건 중 {exportResultView.rows.length}건 표시 (실패 항목 우선, 나머지 {exportResultView.hidden}건 생략)
                      </div>
                    )}
                  </div>
                )}
              </>
            )}
          </div>
        </section>
      </main>

      <footer className="statusbar">
        <span>{status}</span>
        <span>
          {scanData
            ? `총 ${scanData.totalCharts}개 채보 · 커버 ${scanData.withCoverCount}개 · 스캔 ${scanData.durationMs}ms`
            : "대기 중"}
        </span>
      </footer>
    </div>
  );
}
