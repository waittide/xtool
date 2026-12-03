export type RuntimeMode = 'web' | 'desktop'

export type ApiStyle = 'message' | 'response' | 'completion'

export type SubtitleFormat = 'srt' | 'vtt' | 'ass' | 'txt'

export type SubtitleExportMode =
  | 'source_only'
  | 'target_only'
  | 'source_then_target'
  | 'target_then_source'

export interface Capabilities {
  translate: boolean
  subtitle: boolean
  remote_asr: boolean
  local_onnx: boolean
  local_whisper: boolean
  local_ocr: boolean
  remote_ocr: boolean
  diarize: boolean
  desktop_native_fs: boolean
}

export interface SystemInfo {
  version: string
  build_id: string
  runtime_mode: RuntimeMode
  auth_required: boolean
  authenticated: boolean
  ffmpeg_available: boolean
  ffmpeg_version?: string | null
  data_dir?: string | null
  capabilities: Capabilities
}

export type SubtitleOverlayMode = 'off' | 'source' | 'translation' | 'bilingual'

export interface UiPreferences {
  theme: 'system' | 'light' | 'dark'
  locale: 'zh-CN' | 'en'
  last_tool: string
  sidebar_collapsed: boolean
  translate_sidebar_collapsed: boolean
  default_llm_provider: string
  default_asr_provider: string
  default_local_asr_model: string
  default_local_ocr_model: string
  default_remote_ocr_provider: string
  subtitle_export_mode: SubtitleExportMode
  subtitle_export_format: SubtitleFormat
  subtitle_overlay_mode: SubtitleOverlayMode
  subtitle_overlay_x: number
  subtitle_overlay_y: number
}

export interface LanguageItem {
  code: string
  name: string
}

export interface LlmSourceConfig {
  api_style: ApiStyle
  base_url: string
  api_key: string
  temperature?: number | null
  top_p?: number | null
  top_k?: number | null
}

export interface LlmCapabilities {
  text: boolean
  vision: boolean
  audio: boolean
  reasoning: boolean
}

export interface LlmConfig {
  api_style: ApiStyle
  base_url: string
  api_key: string
  model: string
  source_id?: string | null
  capabilities?: LlmCapabilities
  temperature?: number | null
  top_p?: number | null
  top_k?: number | null
}

export interface AsrProviderConfig {
  base_url: string
  api_key: string
  model: string
  prompt?: string | null
}

// ---- Translate ----

export type ProjectKind = 'text' | 'subtitle'
export type RunStatus = 'not_started' | 'running' | 'paused' | 'completed'
export type ItemStatus = 'success' | 'failure' | 'translating' | 'waiting'

export interface LlmUsage {
  input: number
  output: number
}

export interface TranslateProjectConfig {
  task_limit: number
  retry_limit: number
  task_timeout_ms: number
  provider: string
}

export interface ItemCounts {
  total: number
  ignore: number
  success: number
  failure: number
  translating: number
  waiting: number
}

export interface TranslateProjectSummary {
  id: string
  name: string
  kind: ProjectKind
  files: string[]
  source_language: string
  target_language: string
  running_time_ms: number
  token_usage: LlmUsage
  run_status: RunStatus
  created_at_ms: number
  updated_at_ms: number
  config: TranslateProjectConfig
  counts: ItemCounts
}

export interface TranslateItemView {
  file: string
  line: number
  status: ItemStatus
  source: string
  target: string | null
  reason: string | null
  start_ms?: number
  end_ms?: number
  speaker?: string
}

export interface TranslateItemPage {
  total: number
  offset: number
  limit: number
  items: TranslateItemView[]
}

// ---- Subtitle ----

export type AsrBackendKind = 'cloud' | 'local'
export type TranscribeJobStatus =
  | 'idle'
  | 'preparing'
  | 'transcribing'
  | 'completed'
  | 'failed'
  | 'cancelled'

export type SubtitleTrackKind = 'text' | 'bitmap'
export type SubtitleWriteTarget = 'source' | 'translation'
export type OcrMode = 'bitmap_track' | 'hardsub'
export type OcrBackendKind = 'local' | 'remote'

export interface EmbeddedSubtitleTrack {
  stream_index: number
  subtitle_index: number
  codec_name: string
  language?: string | null
  title?: string | null
  is_default: boolean
  is_forced: boolean
  kind: SubtitleTrackKind
}

export interface MediaMetadata {
  filename: string
  mime_type: string
  size_bytes: number
  duration_ms?: number | null
  has_video: boolean
  has_audio: boolean
  subtitle_tracks: EmbeddedSubtitleTrack[]
}

export interface OcrRoi {
  x: number
  y: number
  width: number
  height: number
}

export interface OcrParams {
  mode: OcrMode
  backend: OcrBackendKind
  stream_index?: number | null
  local_model: string
  llm_provider: string
  language: string
  target: SubtitleWriteTarget
  fps: number
  roi: OcrRoi
  concurrency: number
}

export interface ExtractTrackRequest {
  stream_index: number
  target: SubtitleWriteTarget
}

export interface WordTiming {
  word: string
  start_ms: number
  end_ms: number
  probability?: number | null
}

export interface TranscriptSegment {
  id: number
  start_ms: number
  end_ms: number
  text: string
  translation?: string | null
  speaker_id?: string | null
  words?: WordTiming[]
}

export interface SpeakerInfo {
  id: string
  name: string
  color: string
}

export interface TranscribeParams {
  backend: AsrBackendKind
  asr_provider: string
  local_model: string
  language: string
  enable_diarize: boolean
  max_speakers?: number | null
  enable_vad: boolean
  use_gpu: boolean
  prompt?: string | null
}

export interface SubtitleProjectSummary {
  id: string
  name: string
  media: MediaMetadata | null
  status: TranscribeJobStatus
  progress: number
  stage_label: string | null
  error_message: string | null
  detected_language: string | null
  segment_count: number
  translated_count: number
  speaker_count: number
  linked_translate_project_id: string | null
  created_at_ms: number
  updated_at_ms: number
}

export interface SubtitleProject {
  id: string
  name: string
  media: MediaMetadata | null
  media_file: string | null
  status: TranscribeJobStatus
  progress: number
  stage_label: string | null
  error_message: string | null
  detected_language: string | null
  last_params: TranscribeParams
  speakers: SpeakerInfo[]
  segments: TranscriptSegment[]
  linked_translate_project_id: string | null
  created_at_ms: number
  updated_at_ms: number
}

export interface ModelInfoView {
  id: string
  engine: string
  category: string
  role?: string | null
  det_model?: string | null
  size_label: string | null
  ram_mb: number | null
  accuracy: number | null
  speed: number | null
  downloaded: boolean
  disk_bytes: number
  language_support: unknown
}

export interface ModelsListResponse {
  local_asr_enabled: boolean
  local_ocr_enabled: boolean
  models: ModelInfoView[]
}

export interface ToolEventEnvelope {
  topic: string
  kind: string
  payload: Record<string, unknown>
}
