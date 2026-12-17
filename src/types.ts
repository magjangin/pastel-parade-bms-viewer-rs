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
  error: string | null;
}

export interface ExportBatchResult {
  total: number;
  succeeded: number;
  failed: number;
  durationMs: number;
  results: ChartExportResult[];
}
