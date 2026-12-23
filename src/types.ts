import type { ListRow } from "./SongRow";

export interface ChartSummary {
  id: string;
  name: string;
  sourceFile: string;
  stageGroup: string;
  bpm: number;
  measureCount: number;
  noteCount: number;
  hasCover: boolean;
  coverName: string | null;
  row: ListRow;
}

export interface ScanResponse {
  gameRoot: string;
  totalCharts: number;
  withCoverCount: number;
  sourceFiles: string[];
  durationMs: number;
  charts: ChartSummary[];
}

export interface WavMappingItem {
  code: string;
  actionChar: string;
  channel: string;
  filename: string;
  count: number;
}

export interface ChartDetailResponse {
  id: string;
  name: string;
  sourceFile: string;
  bpm: number;
  measureCount: number;
  noteCount: number;
  channelCounts: Record<string, number>;
  coverName: string | null;
  coverWidth: number | null;
  coverHeight: number | null;
  coverDataUrl: string | null;
  bmsText: string;
  rawScoreText: string;
  wavMappings: WavMappingItem[];
  /** BMS 변환 중 생긴 경고 (겹친 노트 병합, WAV 테이블 초과) */
  bmsWarnings: string[];
  loadMs: number;
}

export interface ExportOptions {
  includeBms: boolean;
  includeRawScore: boolean;
  includeCover: boolean;
}

export interface ChartExportResult {
  id: string;
  name: string;
  ok: boolean;
  outDir: string;
  filesWritten: string[];
  /** 저장은 됐지만 확인이 필요한 항목 (BMS 변환 경고 등) */
  warnings: string[];
  error: string | null;
}

export interface ExportBatchResult {
  total: number;
  succeeded: number;
  failed: number;
  durationMs: number;
  results: ChartExportResult[];
}
