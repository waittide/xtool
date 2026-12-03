import type {
  ApiStyle,
  AsrProviderConfig,
  ExtractTrackRequest,
  LanguageItem,
  LlmConfig,
  LlmSourceConfig,
  ModelsListResponse,
  OcrParams,
  SubtitleExportMode,
  SubtitleFormat,
  SubtitleProject,
  SubtitleProjectSummary,
  SystemInfo,
  ToolEventEnvelope,
  TranscribeParams,
  TranscriptSegment,
  TranslateItemPage,
  TranslateProjectConfig,
  TranslateProjectSummary,
  UiPreferences,
  SpeakerInfo,
} from '@/types/api'

let sessionToken: string | null = null

export function setSessionToken(token: string | null) {
  sessionToken = token
}

export function getSessionToken(): string | null {
  return sessionToken
}

export class ApiClientError extends Error {
  status: number
  code: string
  constructor(status: number, code: string, message: string) {
    super(message)
    this.status = status
    this.code = code
  }
}

async function request<T>(path: string, init: RequestInit = {}): Promise<T> {
  const headers = new Headers(init.headers)
  if (sessionToken && !headers.has('Authorization')) {
    headers.set('Authorization', `Bearer ${sessionToken}`)
  }
  if (init.body && !(init.body instanceof FormData) && !headers.has('Content-Type')) {
    headers.set('Content-Type', 'application/json')
  }

  const resp = await fetch(path, {
    ...init,
    headers,
    credentials: 'same-origin',
    cache: 'no-store',
  })

  if (!resp.ok) {
    let code = 'request_failed'
    let message = `HTTP ${resp.status}`
    try {
      const data = (await resp.json()) as { error?: { code?: string; message?: string } }
      if (data?.error?.code) code = data.error.code
      if (data?.error?.message) message = data.error.message
    } catch {
      // ignore non-json error body
    }
    throw new ApiClientError(resp.status, code, message)
  }

  if (resp.status === 204) {
    return undefined as T
  }
  return (await resp.json()) as T
}

export function appendAuthQuery(url: string): string {
  if (!sessionToken) return url
  const sep = url.includes('?') ? '&' : '?'
  return `${url}${sep}token=${encodeURIComponent(sessionToken)}`
}

function uploadWithProgress<T>(
  path: string,
  form: FormData,
  onProgress?: (pct: number) => void,
): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const xhr = new XMLHttpRequest()
    xhr.open('POST', path, true)
    xhr.withCredentials = true
    if (sessionToken) {
      xhr.setRequestHeader('Authorization', `Bearer ${sessionToken}`)
    }
    xhr.upload.onprogress = (ev) => {
      if (ev.lengthComputable && onProgress) {
        onProgress(Math.min(100, Math.round((ev.loaded / ev.total) * 100)))
      }
    }
    xhr.onerror = () => reject(new ApiClientError(0, 'network_error', 'Network upload error'))
    xhr.onload = () => {
      if (xhr.status >= 200 && xhr.status < 300) {
        if (xhr.status === 204) {
          resolve(undefined as T)
          return
        }
        try {
          resolve(JSON.parse(xhr.responseText) as T)
        } catch {
          reject(new ApiClientError(xhr.status, 'invalid_json', 'Invalid server response'))
        }
        return
      }
      let code = 'request_failed'
      let message = `HTTP ${xhr.status}`
      try {
        const data = JSON.parse(xhr.responseText) as { error?: { code?: string; message?: string } }
        if (data?.error?.code) code = data.error.code
        if (data?.error?.message) message = data.error.message
      } catch {
        // ignore non-json error body
      }
      reject(new ApiClientError(xhr.status, code, message))
    }
    xhr.send(form)
  })
}

export const api = {
  // System & Auth
  systemInfo: () => request<SystemInfo>('/api/system/info'),
  bootstrapDesktop: (token: string) =>
    request<{ authenticated: boolean; token: string }>('/api/system/bootstrap', {
      method: 'POST',
      body: JSON.stringify({ token }),
    }),
  login: (password: string) =>
    request<{ authenticated: boolean; token: string }>('/api/system/login', {
      method: 'POST',
      body: JSON.stringify({ password }),
    }),
  logout: () => request<void>('/api/system/logout', { method: 'POST' }),
  languages: () => request<LanguageItem[]>('/api/system/languages'),
  getPreferences: () => request<UiPreferences>('/api/system/preferences'),
  updatePreferences: (prefs: UiPreferences) =>
    request<UiPreferences>('/api/system/preferences', {
      method: 'PUT',
      body: JSON.stringify(prefs),
    }),

  // Providers (AstrBot-style Sources + Model Instances)
  listLlmSources: () => request<Record<string, LlmSourceConfig>>('/api/system/providers/llm-sources'),
  upsertLlmSource: (id: string, cfg: LlmSourceConfig) =>
    request<{ sources: Record<string, LlmSourceConfig>; providers: Record<string, LlmConfig> }>(
      `/api/system/providers/llm-sources/${encodeURIComponent(id)}`,
      {
        method: 'PUT',
        body: JSON.stringify(cfg),
      },
    ),
  deleteLlmSource: (id: string) =>
    request<{ sources: Record<string, LlmSourceConfig>; providers: Record<string, LlmConfig> }>(
      `/api/system/providers/llm-sources/${encodeURIComponent(id)}`,
      { method: 'DELETE' },
    ),
  probeLlmSourceModels: (payload: {
    api_style: ApiStyle
    base_url: string
    api_key: string
    source_id?: string
  }) =>
    request<{ models: string[] }>('/api/system/providers/llm-sources/probe-models', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),

  listLlmProviders: () => request<Record<string, LlmConfig>>('/api/system/providers/llm'),
  upsertLlmInstance: (id: string, config: LlmConfig) =>
    request<Record<string, LlmConfig>>('/api/system/providers/llm/instance', {
      method: 'POST',
      body: JSON.stringify({ id, config }),
    }),
  deleteLlmInstance: (id: string) =>
    request<Record<string, LlmConfig>>('/api/system/providers/llm/instance/delete', {
      method: 'POST',
      body: JSON.stringify({ id }),
    }),
  testLlmInstance: (id: string) =>
    request<{ ok: boolean; latency_ms: number; detail: string }>('/api/system/providers/llm/test', {
      method: 'POST',
      body: JSON.stringify({ id }),
    }),
  upsertLlmProvider: (name: string, cfg: LlmConfig) =>
    request<Record<string, LlmConfig>>(`/api/system/providers/llm/${encodeURIComponent(name)}`, {
      method: 'PUT',
      body: JSON.stringify(cfg),
    }),
  deleteLlmProvider: (name: string) =>
    request<Record<string, LlmConfig>>(`/api/system/providers/llm/${encodeURIComponent(name)}`, {
      method: 'DELETE',
    }),
  fetchLlmModels: (name: string) =>
    request<{ models: string[] }>(`/api/system/providers/llm/${encodeURIComponent(name)}/models`, {
      method: 'POST',
    }),

  listAsrProviders: () => request<Record<string, AsrProviderConfig>>('/api/system/providers/asr'),
  upsertAsrProvider: (name: string, cfg: AsrProviderConfig) =>
    request<Record<string, AsrProviderConfig>>(
      `/api/system/providers/asr/${encodeURIComponent(name)}`,
      {
        method: 'PUT',
        body: JSON.stringify(cfg),
      },
    ),
  deleteAsrProvider: (name: string) =>
    request<Record<string, AsrProviderConfig>>(
      `/api/system/providers/asr/${encodeURIComponent(name)}`,
      {
        method: 'DELETE',
      },
    ),
  testAsrProvider: (name: string) =>
    request<{ ok: boolean; detail: string }>(
      `/api/system/providers/asr/${encodeURIComponent(name)}/test`,
      { method: 'POST' },
    ),

  // Translate
  listTranslateProjects: () => request<TranslateProjectSummary[]>('/api/translate/projects'),
  getTranslateProject: (id: string) =>
    request<TranslateProjectSummary>(`/api/translate/projects/${encodeURIComponent(id)}`),
  uploadTranslateProject: (form: FormData, onProgress?: (pct: number) => void) =>
    uploadWithProgress<TranslateProjectSummary>('/api/translate/projects/upload', form, onProgress),
  importTranslateLocalPath: (payload: {
    path: string
    name?: string
    source_language: string
    target_language: string
    config: TranslateProjectConfig
  }) =>
    request<TranslateProjectSummary>('/api/translate/projects/from-local-path', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  deleteTranslateProject: (id: string) =>
    request<void>(`/api/translate/projects/${encodeURIComponent(id)}`, { method: 'DELETE' }),
  updateTranslateConfig: (
    id: string,
    payload: {
      config: TranslateProjectConfig
      source_language?: string
      target_language?: string
    },
  ) =>
    request<TranslateProjectSummary>(`/api/translate/projects/${encodeURIComponent(id)}/config`, {
      method: 'PATCH',
      body: JSON.stringify(payload),
    }),
  startTranslate: (id: string) =>
    request<TranslateProjectSummary>(`/api/translate/projects/${encodeURIComponent(id)}/start`, {
      method: 'POST',
    }),
  pauseTranslate: (id: string) =>
    request<{ paused: boolean }>(`/api/translate/projects/${encodeURIComponent(id)}/pause`, {
      method: 'POST',
    }),
  retryFailedTranslate: (id: string) =>
    request<{ requeued: number }>(
      `/api/translate/projects/${encodeURIComponent(id)}/retry-failed`,
      { method: 'POST' },
    ),
  queryTranslateItems: (
    id: string,
    params: { status?: string; file?: string; q?: string; offset?: number; limit?: number },
  ) => {
    const sp = new URLSearchParams()
    if (params.status) sp.set('status', params.status)
    if (params.file) sp.set('file', params.file)
    if (params.q) sp.set('q', params.q)
    if (params.offset != null) sp.set('offset', String(params.offset))
    if (params.limit != null) sp.set('limit', String(params.limit))
    return request<TranslateItemPage>(
      `/api/translate/projects/${encodeURIComponent(id)}/items?${sp.toString()}`,
    )
  },
  updateTranslateItem: (id: string, file: string, line: number, target: string) =>
    request<void>(`/api/translate/projects/${encodeURIComponent(id)}/items`, {
      method: 'PATCH',
      body: JSON.stringify({ file, line, target }),
    }),
  translateExportUrl: (id: string, format: SubtitleFormat, mode: SubtitleExportMode) =>
    appendAuthQuery(
      `/api/translate/projects/${encodeURIComponent(id)}/export?format=${format}&mode=${mode}`,
    ),

  // Subtitle
  listSubtitleProjects: () => request<SubtitleProjectSummary[]>('/api/subtitle/projects'),
  getSubtitleProject: (id: string) =>
    request<SubtitleProject>(`/api/subtitle/projects/${encodeURIComponent(id)}`),
  uploadSubtitleProject: (form: FormData, onProgress?: (pct: number) => void) =>
    uploadWithProgress<SubtitleProject>('/api/subtitle/projects/upload', form, onProgress),
  importSubtitleLocalPath: (path: string, name?: string) =>
    request<SubtitleProject>('/api/subtitle/projects/from-local-path', {
      method: 'POST',
      body: JSON.stringify({ path, name }),
    }),
  deleteSubtitleProject: (id: string) =>
    request<void>(`/api/subtitle/projects/${encodeURIComponent(id)}`, { method: 'DELETE' }),
  subtitleMediaUrl: (id: string) =>
    appendAuthQuery(`/api/subtitle/projects/${encodeURIComponent(id)}/media`),
  extractSubtitleTrack: (id: string, req: ExtractTrackRequest) =>
    request<SubtitleProject>(`/api/subtitle/projects/${encodeURIComponent(id)}/extract-track`, {
      method: 'POST',
      body: JSON.stringify(req),
    }),
  startSubtitleOcr: (id: string, params: OcrParams) =>
    request<SubtitleProjectSummary>(`/api/subtitle/projects/${encodeURIComponent(id)}/ocr`, {
      method: 'POST',
      body: JSON.stringify(params),
    }),
  startTranscribe: (id: string, params: TranscribeParams) =>
    request<SubtitleProjectSummary>(`/api/subtitle/projects/${encodeURIComponent(id)}/transcribe`, {
      method: 'POST',
      body: JSON.stringify(params),
    }),
  cancelTranscribe: (id: string) =>
    request<{ cancelled: boolean }>(`/api/subtitle/projects/${encodeURIComponent(id)}/cancel`, {
      method: 'POST',
    }),
  updateSubtitleSegments: (
    id: string,
    segments: TranscriptSegment[],
    speakers?: SpeakerInfo[],
  ) =>
    request<SubtitleProject>(`/api/subtitle/projects/${encodeURIComponent(id)}/segments`, {
      method: 'PUT',
      body: JSON.stringify({ segments, speakers }),
    }),
  subtitleExportUrl: (id: string, format: SubtitleFormat, mode: SubtitleExportMode) =>
    appendAuthQuery(
      `/api/subtitle/projects/${encodeURIComponent(id)}/export?format=${format}&mode=${mode}`,
    ),
  sendSubtitleToTranslate: (
    id: string,
    payload: { source_language?: string; target_language: string; provider: string },
  ) =>
    request<TranslateProjectSummary>(
      `/api/subtitle/projects/${encodeURIComponent(id)}/send-to-translate`,
      {
        method: 'POST',
        body: JSON.stringify(payload),
      },
    ),
  syncSubtitleFromTranslate: (id: string) =>
    request<SubtitleProject>(`/api/subtitle/projects/${encodeURIComponent(id)}/sync-translate`, {
      method: 'POST',
    }),

  // Models
  listModels: () => request<ModelsListResponse>('/api/subtitle/models'),
  downloadModel: (id: string) =>
    request<void>(`/api/subtitle/models/${encodeURIComponent(id)}/download`, { method: 'POST' }),
  cancelModelDownload: (id: string) =>
    request<{ cancelled: boolean }>(`/api/subtitle/models/${encodeURIComponent(id)}/cancel`, {
      method: 'POST',
    }),
  deleteModel: (id: string) =>
    request<{ deleted: boolean }>(`/api/subtitle/models/${encodeURIComponent(id)}`, {
      method: 'DELETE',
    }),
}

type EventListener = (ev: ToolEventEnvelope) => void
type StatusListener = (connected: boolean, reconnected: boolean) => void

class SseHub {
  private es: EventSource | null = null
  private listeners = new Set<EventListener>()
  private statusListeners = new Set<StatusListener>()
  private reconnectTimer: number | null = null
  private attempt = 0
  private hasConnectedOnce = false

  connect() {
    if (this.es) return
    const url = appendAuthQuery('/api/system/events')
    const es = new EventSource(url)
    const handle = (e: MessageEvent) => {
      try {
        const parsed = JSON.parse(e.data) as ToolEventEnvelope
        for (const fn of this.listeners) fn(parsed)
      } catch {
        // ignore heartbeat/invalid
      }
    }
    es.onopen = () => {
      const wasReconnect = this.hasConnectedOnce && this.attempt > 0
      this.hasConnectedOnce = true
      this.attempt = 0
      for (const fn of this.statusListeners) fn(true, wasReconnect)
    }
    es.addEventListener('translate', handle)
    es.addEventListener('subtitle', handle)
    es.addEventListener('system', handle)
    es.onerror = () => {
      es.close()
      this.es = null
      for (const fn of this.statusListeners) fn(false, false)
      if (this.reconnectTimer == null) {
        const delayMs = Math.min(15_000, Math.round(1500 * Math.pow(2, this.attempt)))
        this.attempt = Math.min(this.attempt + 1, 5)
        this.reconnectTimer = window.setTimeout(() => {
          this.reconnectTimer = null
          this.connect()
        }, delayMs)
      }
    }
    this.es = es
  }

  disconnect() {
    if (this.reconnectTimer != null) {
      window.clearTimeout(this.reconnectTimer)
      this.reconnectTimer = null
    }
    if (this.es) {
      this.es.close()
      this.es = null
    }
    this.attempt = 0
  }

  subscribe(fn: EventListener): () => void {
    this.listeners.add(fn)
    return () => {
      this.listeners.delete(fn)
    }
  }

  onStatus(fn: StatusListener): () => void {
    this.statusListeners.add(fn)
    return () => {
      this.statusListeners.delete(fn)
    }
  }
}

export const sseHub = new SseHub()

export function formatTimeMs(ms: number): string {
  const totalSec = Math.floor(Math.max(0, ms) / 1000)
  const h = Math.floor(totalSec / 3600)
  const m = Math.floor((totalSec % 3600) / 60)
  const s = totalSec % 60
  const rem = Math.floor(Math.max(0, ms) % 1000)
  const pad2 = (n: number) => String(n).padStart(2, '0')
  const pad3 = (n: number) => String(n).padStart(3, '0')
  return `${pad2(h)}:${pad2(m)}:${pad2(s)}.${pad3(rem)}`
}

export function parseTimeInputMs(raw: string): number | null {
  const clean = raw.trim().replace(',', '.')
  const [hms, frac] = clean.split('.')
  const parts = hms.split(':').map((p) => Number(p))
  if (parts.some((n) => Number.isNaN(n) || n < 0)) return null
  let h = 0
  let m = 0
  let s = 0
  if (parts.length === 3) {
    ;[h, m, s] = parts
  } else if (parts.length === 2) {
    ;[m, s] = parts
  } else if (parts.length === 1) {
    s = parts[0]
  } else {
    return null
  }
  const ms = frac ? Number(frac.padEnd(3, '0').slice(0, 3)) : 0
  if (Number.isNaN(ms)) return null
  return h * 3600_000 + m * 60_000 + s * 1000 + ms
}
