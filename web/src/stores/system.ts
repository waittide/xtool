import { defineStore } from 'pinia'
import { computed, ref } from 'vue'
import { i18n } from '@/i18n'
import { api, setSessionToken, sseHub } from '@/lib/api'
import type {
  AsrProviderConfig,
  LanguageItem,
  LlmConfig,
  LlmSourceConfig,
  ModelInfoView,
  SystemInfo,
  UiPreferences,
} from '@/types/api'

const DEFAULT_PREFS: UiPreferences = {
  theme: 'system',
  locale: 'zh-CN',
  last_tool: 'home',
  sidebar_collapsed: false,
  translate_sidebar_collapsed: false,
  default_llm_provider: '',
  default_asr_provider: '',
  default_local_asr_model: 'sense-voice',
  default_local_ocr_model: 'ocr-chinese',
  default_remote_ocr_provider: '',
  subtitle_export_mode: 'source_then_target',
  subtitle_export_format: 'srt',
  subtitle_overlay_mode: 'bilingual',
  subtitle_overlay_x: 0.5,
  subtitle_overlay_y: 0.88,
}

export interface ModelDownloadProgress {
  progress: number
  status: 'downloading' | 'completed' | 'failed'
  error?: string
}

export const useSystemStore = defineStore('system', () => {
  const ready = ref(false)
  const info = ref<SystemInfo | null>(null)
  const preferences = ref<UiPreferences>({ ...DEFAULT_PREFS })
  const languages = ref<LanguageItem[]>([])
  const llmSources = ref<Record<string, LlmSourceConfig>>({})
  const llmProviders = ref<Record<string, LlmConfig>>({})
  const asrProviders = ref<Record<string, AsrProviderConfig>>({})
  const models = ref<ModelInfoView[]>([])
  const localAsrEnabled = ref(false)
  const localOcrEnabled = ref(false)
  const modelDownloads = ref<Record<string, ModelDownloadProgress>>({})
  const toastMessage = ref<{ text: string; tone: 'info' | 'error' | 'success' } | null>(null)
  const sseConnected = ref(true)
  let toastTimer: number | null = null
  let sseUnsub: (() => void) | null = null
  let sseStatusUnsub: (() => void) | null = null

  const authenticated = computed(() => !info.value?.auth_required || !!info.value?.authenticated)
  const isDesktop = computed(() => info.value?.runtime_mode === 'desktop')
  const visionLlmNames = computed(() =>
    Object.entries(llmProviders.value)
      .filter(([, cfg]) => !!cfg.capabilities?.vision)
      .map(([id]) => id),
  )

  function notify(text: string, tone: 'info' | 'error' | 'success' = 'info') {
    toastMessage.value = { text, tone }
    if (toastTimer != null) window.clearTimeout(toastTimer)
    toastTimer = window.setTimeout(() => {
      toastMessage.value = null
      toastTimer = null
    }, 3600)
  }

  function applyTheme(theme: UiPreferences['theme']) {
    const root = document.documentElement
    const prefersDark = window.matchMedia('(prefers-color-scheme: dark)').matches
    const dark = theme === 'dark' || (theme === 'system' && prefersDark)
    root.classList.toggle('dark', dark)
  }

  function applyLocale(locale: UiPreferences['locale']) {
    i18n.global.locale.value = locale
    document.documentElement.lang = locale
  }

  /**
   * Consume Tauri desktop `#_app_boot=<launch_token>` hash once, exchange for an HttpOnly
   * session cookie + in-memory Bearer token, and strip the hash from history immediately.
   */
  async function consumeDesktopBootHash() {
    const hash = window.location.hash
    const match = hash.match(/#_app_boot=([^&]+)/)
    if (!match) return
    const launchToken = decodeURIComponent(match[1])
    // Strip boot token from URL bar immediately
    const cleanUrl = window.location.pathname + window.location.search
    window.history.replaceState(null, '', cleanUrl)
    try {
      const res = await api.bootstrapDesktop(launchToken)
      setSessionToken(res.token)
    } catch (err) {
      console.error('Desktop bootstrap failed:', err)
    }
  }

  async function init() {
    await consumeDesktopBootHash()
    try {
      info.value = await api.systemInfo()
      if (authenticated.value) {
        await loadAuthedBootstrapData()
      }
    } finally {
      ready.value = true
    }
  }

  async function loadAuthedBootstrapData() {
    const [prefs, langs, sources, llms, asrs, modelRes] = await Promise.all([
      api.getPreferences(),
      api.languages(),
      api.listLlmSources(),
      api.listLlmProviders(),
      api.listAsrProviders(),
      api.listModels(),
    ])
    preferences.value = prefs
    languages.value = langs
    llmSources.value = sources
    llmProviders.value = llms
    asrProviders.value = asrs
    models.value = modelRes.models
    localAsrEnabled.value = modelRes.local_asr_enabled
    localOcrEnabled.value = modelRes.local_ocr_enabled

    applyTheme(prefs.theme)
    applyLocale(prefs.locale)
    connectSse()
  }

  function connectSse() {
    sseHub.connect()
    if (!sseStatusUnsub) {
      sseStatusUnsub = sseHub.onStatus((connected, reconnected) => {
        sseConnected.value = connected
        if (reconnected) {
          void refreshModels()
        }
      })
    }
    if (sseUnsub) return
    sseUnsub = sseHub.subscribe((ev) => {
      if (ev.topic === 'subtitle' && ev.kind === 'model_download') {
        const modelId = String(ev.payload.model_id ?? '')
        const status = ev.payload.status as ModelDownloadProgress['status']
        const progress = Number(ev.payload.progress ?? 0)
        const error = ev.payload.error ? String(ev.payload.error) : undefined
        if (!modelId) return
        modelDownloads.value = {
          ...modelDownloads.value,
          [modelId]: { progress, status, error },
        }
        if (status === 'completed' || status === 'failed') {
          void refreshModels()
          if (status === 'completed') {
            notify(i18n.global.t('toast.modelDownloadDone', { id: modelId }), 'success')
          } else if (error) {
            notify(i18n.global.t('toast.modelDownloadFailed', { id: modelId, error }), 'error')
          }
        }
      }
    })
  }

  async function login(password: string) {
    const res = await api.login(password)
    setSessionToken(res.token)
    info.value = await api.systemInfo()
    await loadAuthedBootstrapData()
  }

  async function logout() {
    try {
      await api.logout()
    } finally {
      sseHub.disconnect()
      setSessionToken(null)
      info.value = await api.systemInfo()
    }
  }

  async function savePreferences(patch: Partial<UiPreferences>) {
    const next: UiPreferences = { ...preferences.value, ...patch }
    preferences.value = next
    applyTheme(next.theme)
    applyLocale(next.locale)
    try {
      preferences.value = await api.updatePreferences(next)
    } catch (err) {
      notify(err instanceof Error ? err.message : i18n.global.t('toast.savePrefsFailed'), 'error')
    }
  }

  async function refreshProviders() {
    const [sources, llms, asrs] = await Promise.all([
      api.listLlmSources(),
      api.listLlmProviders(),
      api.listAsrProviders(),
    ])
    llmSources.value = sources
    llmProviders.value = llms
    asrProviders.value = asrs
  }

  async function refreshModels() {
    const res = await api.listModels()
    models.value = res.models
    localAsrEnabled.value = res.local_asr_enabled
    localOcrEnabled.value = res.local_ocr_enabled
  }

  return {
    ready,
    info,
    preferences,
    languages,
    llmSources,
    llmProviders,
    asrProviders,
    models,
    localAsrEnabled,
    localOcrEnabled,
    modelDownloads,
    toastMessage,
    sseConnected,
    authenticated,
    isDesktop,
    visionLlmNames,
    notify,
    init,
    login,
    logout,
    savePreferences,
    refreshProviders,
    refreshModels,
  }
})
