<script setup lang="ts">
import {
  AudioLines,
  Brain,
  Check,
  CheckCircle2,
  Download,
  Eye,
  EyeOff,
  Image as ImageIcon,
  MessageSquare,
  Mic,
  Minus,
  Pencil,
  Plus,
  RefreshCw,
  ScanText,
  Search,
  Server,
  SlidersHorizontal,
  Star,
  Trash2,
  Users,
  X,
  Zap,
} from 'lucide-vue-next'
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  Badge,
  Button,
  Card,
  ConfirmDialog,
  Dialog,
  Input,
  Label,
  Progress,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
  Separator,
  Switch,
  Tabs,
  TabsList,
  TabsTrigger,
} from '@/components/ui'
import { api } from '@/lib/api'
import { useSystemStore } from '@/stores/system'
import type {
  ApiStyle,
  AsrProviderConfig,
  LlmCapabilities,
  LlmConfig,
  LlmSourceConfig,
} from '@/types/api'

const store = useSystemStore()
const { t } = useI18n()
const activeTab = ref<'llm' | 'asr' | 'ocr' | 'diarize'>('llm')

// Destructive action confirmation state
const confirmDialog = ref<{
  open: boolean
  title: string
  description: string
  onConfirm: (() => Promise<void>) | null
}>({
  open: false,
  title: '',
  description: '',
  onConfirm: null,
})
const confirmingAction = ref(false)

function askConfirm(description: string, onConfirm: () => Promise<void>) {
  confirmDialog.value = {
    open: true,
    title: t('common.confirmDeleteTitle'),
    description,
    onConfirm,
  }
}

async function runConfirmedAction() {
  if (!confirmDialog.value.onConfirm) return
  confirmingAction.value = true
  try {
    await confirmDialog.value.onConfirm()
    confirmDialog.value.open = false
  } finally {
    confirmingAction.value = false
  }
}

// =========================================================================
// Tab 1: LLM Workbench (AstrBot Source -> Models two-tier architecture)
// =========================================================================

interface LlmPreset {
  id: string
  label: string
  api_style: ApiStyle
  base_url: string
  hint: string
}

const llmPresets = computed<LlmPreset[]>(() => [
  { id: 'openai', label: 'OpenAI', api_style: 'completion', base_url: 'https://api.openai.com/v1', hint: 'Chat Completions / Responses' },
  { id: 'anthropic', label: 'Anthropic Claude', api_style: 'message', base_url: 'https://api.anthropic.com/v1', hint: 'Messages API' },
  { id: 'deepseek', label: 'DeepSeek', api_style: 'completion', base_url: 'https://api.deepseek.com/v1', hint: t('models.presetHintOpenaiCompat') },
  { id: 'gemini', label: 'Google Gemini', api_style: 'completion', base_url: 'https://generativelanguage.googleapis.com/v1beta/openai', hint: t('models.presetHintOpenaiCompat') },
  { id: 'openrouter', label: 'OpenRouter', api_style: 'completion', base_url: 'https://openrouter.ai/api/v1', hint: t('models.presetHintMulti') },
  { id: 'siliconflow', label: 'SiliconFlow', api_style: 'completion', base_url: 'https://api.siliconflow.cn/v1', hint: t('models.presetHintOpenaiCompat') },
  { id: 'ollama', label: `Ollama (${t('subtitle.local')})`, api_style: 'completion', base_url: 'http://127.0.0.1:11434/v1', hint: t('models.presetHintLocal') },
  { id: 'custom', label: t('models.customProvider'), api_style: 'completion', base_url: '', hint: t('models.presetHintCustom') },
])

const apiStyles: Array<{ value: ApiStyle; label: string }> = [
  { value: 'completion', label: 'OpenAI Chat Completions' },
  { value: 'response', label: 'OpenAI Responses' },
  { value: 'message', label: 'Anthropic Messages' },
]

const mergedLlmSources = computed<Record<string, LlmSourceConfig>>(() => {
  const out: Record<string, LlmSourceConfig> = { ...store.llmSources }
  for (const [key, cfg] of Object.entries(store.llmProviders)) {
    const srcId = cfg.source_id || (key.includes('/') ? key.split('/')[0] : key)
    if (!out[srcId]) {
      out[srcId] = {
        api_style: cfg.api_style,
        base_url: cfg.base_url,
        api_key: cfg.api_key,
        temperature: cfg.temperature ?? null,
        top_p: cfg.top_p ?? null,
        top_k: cfg.top_k ?? null,
      }
    }
  }
  return out
})

const llmSourceIds = computed(() => Object.keys(mergedLlmSources.value))
const selectedSourceId = ref<string | null>(null)
const isNewSource = ref(false)
const showPresetDialog = ref(false)
const showApiKey = ref(false)

const sourceIdInput = ref('')
const sourceForm = ref<LlmSourceConfig>({
  api_style: 'completion',
  base_url: 'https://api.openai.com/v1',
  api_key: '',
  temperature: 0.3,
  top_p: null,
  top_k: null,
})

const sourceTempStr = computed({
  get: () => (sourceForm.value.temperature != null ? String(sourceForm.value.temperature) : ''),
  set: (v: string) => {
    const n = Number(v)
    sourceForm.value.temperature = v.trim() === '' || Number.isNaN(n) ? null : n
  },
})

const savingSource = ref(false)
const fetchingModels = ref(false)
const availableModels = ref<string[]>([])
const availableSearch = ref('')
const manualModelId = ref('')
const testingInstanceId = ref<string | null>(null)
const testResults = ref<Record<string, { ok: boolean; detail: string }>>({})

// Per-model capability & parameter dialog
const showModelCapDialog = ref(false)
const editingInstanceId = ref<string | null>(null)
const editingModelForm = ref<{
  capabilities: LlmCapabilities
  temperature: string
  top_p: string
  top_k: string
}>({
  capabilities: { text: true, vision: false, audio: false, reasoning: false },
  temperature: '',
  top_p: '',
  top_k: '',
})

function inferModelCapabilities(modelName: string): LlmCapabilities {
  const m = modelName.toLowerCase()
  const vision =
    /(4o|4\.1|4\.5|gpt-5|claude-3|claude-4|claude-(sonnet|opus|haiku)|gemini|vl|vision|glm-4v|pixtral|llava|internvl|minicpm-v|qvq|omni)/.test(
      m,
    )
  const reasoning = /(^o[134](-|$)|\/o[134](-|$)|deepseek-r1|reasoner|thinking|qwq|qvq)/.test(m)
  const audio = /(audio|gemini-2|omni)/.test(m)
  return { text: true, vision, audio, reasoning }
}

function getCaps(cfg: LlmConfig): LlmCapabilities {
  return {
    text: cfg.capabilities?.text ?? true,
    vision: cfg.capabilities?.vision ?? false,
    audio: cfg.capabilities?.audio ?? false,
    reasoning: cfg.capabilities?.reasoning ?? false,
  }
}

async function toggleCapability(instanceId: string, cap: keyof LlmCapabilities) {
  const cfg = store.llmProviders[instanceId]
  if (!cfg) return
  const nextCaps = { ...getCaps(cfg), [cap]: !getCaps(cfg)[cap] }
  try {
    await api.upsertLlmInstance(instanceId, { ...cfg, capabilities: nextCaps })
    await store.refreshProviders()
    if (cap === 'vision' && nextCaps.vision && !store.preferences.default_remote_ocr_provider) {
      await store.savePreferences({ default_remote_ocr_provider: instanceId })
    }
  } catch (err) {
    store.notify(err instanceof Error ? err.message : t('toast.updateCapsFailed'), 'error')
  }
}

function openModelCapDialog(instanceId: string) {
  const cfg = store.llmProviders[instanceId]
  if (!cfg) return
  editingInstanceId.value = instanceId
  editingModelForm.value = {
    capabilities: { ...getCaps(cfg) },
    temperature: cfg.temperature != null ? String(cfg.temperature) : '',
    top_p: cfg.top_p != null ? String(cfg.top_p) : '',
    top_k: cfg.top_k != null ? String(cfg.top_k) : '',
  }
  showModelCapDialog.value = true
}

async function saveModelCapabilities() {
  const id = editingInstanceId.value
  if (!id) return
  const cfg = store.llmProviders[id]
  if (!cfg) return
  const parseOptNum = (s: string) => {
    const n = Number(s)
    return s.trim() === '' || Number.isNaN(n) ? null : n
  }
  const nextCfg: LlmConfig = {
    ...cfg,
    capabilities: { ...editingModelForm.value.capabilities },
    temperature: parseOptNum(editingModelForm.value.temperature),
    top_p: parseOptNum(editingModelForm.value.top_p),
    top_k: parseOptNum(editingModelForm.value.top_k),
  }
  try {
    await api.upsertLlmInstance(id, nextCfg)
    await store.refreshProviders()
    if (nextCfg.capabilities?.vision && !store.preferences.default_remote_ocr_provider) {
      await store.savePreferences({ default_remote_ocr_provider: id })
    }
    showModelCapDialog.value = false
    store.notify(t('toast.updatedCaps', { model: cfg.model }), 'success')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : t('toast.saveFailed'), 'error')
  }
}

const visionModels = computed(() =>
  Object.entries(store.llmProviders)
    .filter(([, cfg]) => !!cfg.capabilities?.vision)
    .map(([id, config]) => ({ id, config })),
)

function instanceBelongsToSource(key: string, cfg: LlmConfig, srcId: string): boolean {
  if (cfg.source_id) return cfg.source_id === srcId
  return key === srcId || key.startsWith(`${srcId}/`)
}

function sourceModelCount(srcId: string): number {
  return Object.entries(store.llmProviders).filter(([k, v]) =>
    instanceBelongsToSource(k, v, srcId),
  ).length
}

const currentSourceKey = computed(() =>
  isNewSource.value ? sourceIdInput.value.trim() : (selectedSourceId.value ?? ''),
)

const configuredModelsForSource = computed(() => {
  const sid = currentSourceKey.value
  if (!sid) return []
  return Object.entries(store.llmProviders)
    .filter(([k, v]) => instanceBelongsToSource(k, v, sid))
    .map(([id, config]) => ({ id, config }))
})

const configuredModelNameSet = computed(
  () => new Set(configuredModelsForSource.value.map((m) => m.config.model)),
)

const filteredAvailableModels = computed(() => {
  const q = availableSearch.value.trim().toLowerCase()
  if (!q) return availableModels.value
  return availableModels.value.filter((m) => m.toLowerCase().includes(q))
})

function selectLlmSource(id: string) {
  isNewSource.value = false
  selectedSourceId.value = id
  const src = mergedLlmSources.value[id]
  if (src) {
    sourceIdInput.value = id
    sourceForm.value = {
      api_style: src.api_style,
      base_url: src.base_url,
      api_key: src.api_key,
      temperature: src.temperature ?? null,
      top_p: src.top_p ?? null,
      top_k: src.top_k ?? null,
    }
  }
  availableModels.value = []
  availableSearch.value = ''
  manualModelId.value = ''
  showApiKey.value = false
}

function startNewFromPreset(preset: LlmPreset) {
  showPresetDialog.value = false
  isNewSource.value = true
  selectedSourceId.value = null
  let candidateId = preset.id === 'custom' ? 'my-provider' : preset.id
  if (mergedLlmSources.value[candidateId]) {
    let idx = 2
    while (mergedLlmSources.value[`${candidateId}-${idx}`]) idx++
    candidateId = `${candidateId}-${idx}`
  }
  sourceIdInput.value = candidateId
  sourceForm.value = {
    api_style: preset.api_style,
    base_url: preset.base_url,
    api_key: '',
    temperature: 0.3,
    top_p: null,
    top_k: null,
  }
  availableModels.value = []
  availableSearch.value = ''
  manualModelId.value = ''
  showApiKey.value = false
}

async function saveSource(andFetchModels = false) {
  const id = sourceIdInput.value.trim()
  if (!id) {
    store.notify(t('toast.enterProviderId'), 'error')
    return false
  }
  if (!sourceForm.value.base_url.trim()) {
    store.notify(t('toast.enterBaseUrl'), 'error')
    return false
  }
  savingSource.value = true
  try {
    await api.upsertLlmSource(id, sourceForm.value)
    await store.refreshProviders()
    isNewSource.value = false
    selectedSourceId.value = id
    store.notify(t('toast.savedProvider', { id }), 'success')
    if (andFetchModels) {
      await fetchAvailableModels()
    }
    return true
  } catch (err) {
    store.notify(err instanceof Error ? err.message : t('toast.saveFailed'), 'error')
    return false
  } finally {
    savingSource.value = false
  }
}

async function fetchAvailableModels() {
  if (!sourceForm.value.base_url.trim()) {
    store.notify(t('toast.fillBaseUrlFirst'), 'error')
    return
  }
  fetchingModels.value = true
  try {
    const res = await api.probeLlmSourceModels({
      api_style: sourceForm.value.api_style,
      base_url: sourceForm.value.base_url.trim(),
      api_key: sourceForm.value.api_key,
      source_id: currentSourceKey.value || undefined,
    })
    availableModels.value = res.models
    store.notify(t('toast.fetchedModels', { n: res.models.length }), 'success')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : t('toast.fetchModelsFailed'), 'error')
  } finally {
    fetchingModels.value = false
  }
}

function requestDeleteCurrentSource() {
  const id = selectedSourceId.value
  if (!id) {
    isNewSource.value = false
    if (llmSourceIds.value.length > 0) selectLlmSource(llmSourceIds.value[0])
    return
  }
  askConfirm(t('common.confirmDeleteProvider', { name: id }), deleteCurrentSource)
}

function requestRemoveAsr(name: string) {
  askConfirm(t('common.confirmDeleteProject', { name }), () => removeAsr(name))
}

function requestDeleteModel(id: string) {
  askConfirm(t('common.confirmDeleteModel', { id }), () => deleteModel(id))
}

async function deleteCurrentSource() {
  const id = selectedSourceId.value
  if (!id) {
    isNewSource.value = false
    if (llmSourceIds.value.length > 0) selectLlmSource(llmSourceIds.value[0])
    return
  }
  try {
    await api.deleteLlmSource(id)
    await store.refreshProviders()
    store.notify(t('toast.deletedProvider', { id }), 'info')
    if (llmSourceIds.value.length > 0) selectLlmSource(llmSourceIds.value[0])
    else {
      selectedSourceId.value = null
      isNewSource.value = false
    }
  } catch (err) {
    store.notify(err instanceof Error ? err.message : t('toast.deleteFailed'), 'error')
  }
}

async function addModelToSource(modelName: string) {
  const cleanModel = modelName.trim()
  if (!cleanModel) return
  if (isNewSource.value || !store.llmSources[currentSourceKey.value]) {
    const ok = await saveSource(false)
    if (!ok) return
  }
  const sid = currentSourceKey.value
  const instanceId = `${sid}/${cleanModel}`
  const inferredCaps = inferModelCapabilities(cleanModel)
  const cfg: LlmConfig = {
    api_style: sourceForm.value.api_style,
    base_url: sourceForm.value.base_url.trim(),
    api_key: sourceForm.value.api_key,
    model: cleanModel,
    source_id: sid,
    capabilities: inferredCaps,
    temperature: sourceForm.value.temperature ?? null,
    top_p: sourceForm.value.top_p ?? null,
    top_k: sourceForm.value.top_k ?? null,
  }
  try {
    await api.upsertLlmInstance(instanceId, cfg)
    await store.refreshProviders()
    if (!store.preferences.default_llm_provider) {
      await store.savePreferences({ default_llm_provider: instanceId })
    }
    if (inferredCaps.vision && !store.preferences.default_remote_ocr_provider) {
      await store.savePreferences({ default_remote_ocr_provider: instanceId })
    }
    manualModelId.value = ''
    store.notify(t('toast.addedModel', { model: cleanModel }), 'success')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : t('toast.addModelFailed'), 'error')
  }
}

async function removeModelInstance(instanceId: string) {
  try {
    await api.deleteLlmInstance(instanceId)
    await store.refreshProviders()
    if (store.preferences.default_llm_provider === instanceId) {
      const firstRemaining = Object.keys(store.llmProviders)[0] ?? ''
      await store.savePreferences({ default_llm_provider: firstRemaining })
    }
    store.notify(t('toast.removedItem', { id: instanceId }), 'info')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : t('toast.removeFailed'), 'error')
  }
}

async function toggleModelFromAvailable(modelName: string) {
  const existing = configuredModelsForSource.value.find((m) => m.config.model === modelName)
  if (existing) await removeModelInstance(existing.id)
  else await addModelToSource(modelName)
}

async function testInstance(instanceId: string) {
  testingInstanceId.value = instanceId
  try {
    const res = await api.testLlmInstance(instanceId)
    testResults.value = {
      ...testResults.value,
      [instanceId]: { ok: res.ok, detail: res.detail },
    }
    store.notify(
      res.ok ? `${instanceId}: ${res.detail}` : t('toast.testFailedDetail', { detail: res.detail }),
      res.ok ? 'success' : 'error',
    )
  } catch (err) {
    const msg = err instanceof Error ? err.message : t('toast.testFailed')
    testResults.value = { ...testResults.value, [instanceId]: { ok: false, detail: msg } }
    store.notify(msg, 'error')
  } finally {
    testingInstanceId.value = null
  }
}

// =========================================================================
// Tab 2: ASR (Remote Grid Cards + Local Offline ASR Grid)
// =========================================================================

const asrPresets = computed(() => [
  { id: 'openai-whisper', label: 'OpenAI Whisper', base_url: 'https://api.openai.com/v1', model: 'whisper-1' },
  { id: 'groq-whisper', label: 'Groq Whisper', base_url: 'https://api.groq.com/openai/v1', model: 'whisper-large-v3-turbo' },
  { id: 'siliconflow-asr', label: 'SiliconFlow', base_url: 'https://api.siliconflow.cn/v1', model: 'FunAudioLLM/SenseVoiceSmall' },
  { id: 'custom-asr', label: t('models.custom'), base_url: '', model: 'whisper-1' },
])

const asrNames = computed(() => Object.keys(store.asrProviders))
const showAsrDialog = ref(false)
const editingAsrExisting = ref(false)
const showAsrKey = ref(false)
const asrName = ref('')
const asrForm = ref<AsrProviderConfig>({
  base_url: 'https://api.openai.com/v1',
  api_key: '',
  model: 'whisper-1',
  prompt: '',
})
const asrPromptStr = computed({
  get: () => asrForm.value.prompt ?? '',
  set: (v: string) => {
    asrForm.value.prompt = v || null
  },
})

function openNewAsrDialog() {
  editingAsrExisting.value = false
  asrName.value = 'openai-whisper'
  asrForm.value = {
    base_url: 'https://api.openai.com/v1',
    api_key: '',
    model: 'whisper-1',
    prompt: '',
  }
  showAsrKey.value = false
  showAsrDialog.value = true
}

function applyAsrPreset(p: { id: string; label: string; base_url: string; model: string }) {
  if (!editingAsrExisting.value) asrName.value = p.id
  asrForm.value.base_url = p.base_url
  asrForm.value.model = p.model
}

function openEditAsrDialog(name: string) {
  const cfg = store.asrProviders[name]
  if (!cfg) return
  editingAsrExisting.value = true
  asrName.value = name
  asrForm.value = { ...cfg }
  showAsrKey.value = false
  showAsrDialog.value = true
}

async function saveAsr() {
  const id = asrName.value.trim()
  if (!id) {
    store.notify(t('toast.enterName'), 'error')
    return
  }
  try {
    await api.upsertAsrProvider(id, asrForm.value)
    await store.refreshProviders()
    if (!store.preferences.default_asr_provider) {
      await store.savePreferences({ default_asr_provider: id })
    }
    showAsrDialog.value = false
    store.notify(t('toast.savedItem', { id }), 'success')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : t('toast.saveFailed'), 'error')
  }
}

async function removeAsr(name: string) {
  await api.deleteAsrProvider(name)
  await store.refreshProviders()
  store.notify(t('toast.deletedItem', { id: name }), 'info')
}

async function testAsr(name: string) {
  try {
    const res = await api.testAsrProvider(name)
    store.notify(res.detail, res.ok ? 'success' : 'error')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : t('toast.testFailed'), 'error')
  }
}

const asrSearch = ref('')
const localAsrModels = computed(() => {
  const q = asrSearch.value.trim().toLowerCase()
  return store.models.filter((m) => {
    if (m.category !== 'asr') return false
    if (!q) return true
    return m.id.toLowerCase().includes(q) || m.engine.toLowerCase().includes(q)
  })
})

// =========================================================================
// Tab 3 & 4: OCR & Diarize Local Model Grids
// =========================================================================

const ocrSearch = ref('')
const ocrRoleFilter = ref<'all' | 'rec' | 'det'>('all')
const localOcrModels = computed(() => {
  const q = ocrSearch.value.trim().toLowerCase()
  return store.models.filter((m) => {
    if (m.category !== 'ocr') return false
    if (ocrRoleFilter.value !== 'all' && m.role !== ocrRoleFilter.value) return false
    if (!q) return true
    return m.id.toLowerCase().includes(q) || m.engine.toLowerCase().includes(q)
  })
})

const diarizeModels = computed(() => store.models.filter((m) => m.category === 'diarize'))

function formatLanguages(langSupport: unknown): string {
  if (!langSupport || typeof langSupport !== 'object') return ''
  const obj = langSupport as { kind?: string; languages?: string[] }
  if (obj.kind === 'multilingual') return t('models.multilingual')
  if (Array.isArray(obj.languages) && obj.languages.length > 0) {
    return obj.languages.slice(0, 6).join(', ') + (obj.languages.length > 6 ? '…' : '')
  }
  return ''
}

async function downloadModel(id: string) {
  try {
    await api.downloadModel(id)
    store.notify(t('toast.modelDownloadStarted', { id }), 'info')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : t('toast.modelDownloadStartFailed'), 'error')
  }
}

async function cancelDownload(id: string) {
  await api.cancelModelDownload(id)
  store.notify(t('toast.modelDownloadCancelled', { id }), 'info')
}

async function deleteModel(id: string) {
  await api.deleteModel(id)
  await store.refreshModels()
  store.notify(t('toast.deletedItem', { id }), 'info')
}

function formatBytes(bytes: number): string {
  if (bytes <= 0) return '0 B'
  const units = ['B', 'KB', 'MB', 'GB']
  let i = 0
  let v = bytes
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024
    i++
  }
  return `${v.toFixed(i === 0 ? 0 : 1)} ${units[i]}`
}

onMounted(() => {
  if (llmSourceIds.value.length > 0) selectLlmSource(llmSourceIds.value[0])
})

watch(llmSourceIds, (ids) => {
  if (!selectedSourceId.value && !isNewSource.value && ids.length > 0) {
    selectLlmSource(ids[0])
  }
})
</script>

<template>
  <div class="flex flex-1 flex-col overflow-hidden">
    <!-- Top Capability Tabs (AstrBot Style) -->
    <header class="flex flex-wrap items-center justify-between gap-3 border-b border-border bg-card px-5 py-3">
      <h1 class="text-base font-semibold tracking-tight">{{ t('nav.models') }}</h1>
      <Tabs
        :model-value="activeTab"
        @update:model-value="activeTab = $event as 'llm' | 'asr' | 'ocr' | 'diarize'"
      >
        <TabsList>
          <TabsTrigger value="llm">
            <Server class="size-3.5" />
            <span>{{ t('models.tabLlm', { n: Object.keys(store.llmProviders).length }) }}</span>
          </TabsTrigger>
          <TabsTrigger value="asr">
            <AudioLines class="size-3.5" />
            <span>{{ t('models.tabAsr', { n: asrNames.length + store.models.filter((m) => m.category === 'asr' && m.downloaded).length }) }}</span>
          </TabsTrigger>
          <TabsTrigger value="ocr">
            <ScanText class="size-3.5" />
            <span>{{ t('models.tabOcr', { n: visionModels.length + store.models.filter((m) => m.category === 'ocr' && m.downloaded).length }) }}</span>
          </TabsTrigger>
          <TabsTrigger value="diarize">
            <Users class="size-3.5" />
            <span>{{ t('models.tabDiarize', { done: diarizeModels.filter((m) => m.downloaded).length, total: diarizeModels.length }) }}</span>
          </TabsTrigger>
        </TabsList>
      </Tabs>
    </header>

    <!-- =================================================================== -->
    <!-- Tab 1: LLM Workbench (AstrBot Source -> Models)                     -->
    <!-- =================================================================== -->
    <div v-if="activeTab === 'llm'" class="flex min-h-0 flex-1 overflow-hidden">
      <aside class="flex w-64 shrink-0 flex-col border-r border-border bg-card">
        <div class="flex items-center justify-between border-b border-border px-3.5 py-2.5">
          <span class="text-xs font-semibold text-muted-foreground">{{ t('models.providers') }}</span>
          <Button size="xs" @click="showPresetDialog = true">
            <Plus class="size-3.5" />
            <span>{{ t('common.new') }}</span>
          </Button>
        </div>

        <div class="flex-1 space-y-1.5 overflow-y-auto p-2">
          <div
            v-if="llmSourceIds.length === 0 && !isNewSource"
            class="p-6 text-center text-xs text-muted-foreground"
          >
            {{ t('models.emptyProviders') }}
          </div>

          <Card
            v-for="sid in llmSourceIds"
            :key="sid"
            class="cursor-pointer p-3 transition"
            :class="
              !isNewSource && selectedSourceId === sid
                ? 'border-foreground/40 bg-accent/60'
                : 'hover:border-foreground/20'
            "
            @click="selectLlmSource(sid)"
          >
            <div class="flex items-center justify-between gap-2">
              <span class="truncate text-sm font-medium">{{ sid }}</span>
              <Badge variant="secondary" class="px-1.5 py-0 text-[10px]">
                {{ sourceModelCount(sid) }}
              </Badge>
            </div>
            <p class="mt-1 truncate text-[11px] text-muted-foreground">
              {{ mergedLlmSources[sid]?.base_url || t('common.unset') }}
            </p>
          </Card>

          <Card v-if="isNewSource" class="border-foreground/40 bg-accent/60 p-3">
            <div class="flex items-center justify-between gap-2">
              <span class="truncate text-sm font-medium">{{ sourceIdInput || t('models.newProvider') }}</span>
              <Badge variant="outline" class="px-1.5 py-0 text-[10px]">{{ t('common.new') }}</Badge>
            </div>
          </Card>
        </div>
      </aside>

      <div
        v-if="selectedSourceId || isNewSource"
        class="flex min-w-0 flex-1 flex-col overflow-y-auto p-5"
      >
        <div class="mx-auto flex w-full max-w-4xl flex-col gap-5">
          <Card class="p-5">
            <div class="mb-4 flex flex-wrap items-center justify-between gap-2">
              <div class="flex items-center gap-2">
                <h2 class="text-sm font-semibold">
                  {{ isNewSource ? t('models.addProvider') : selectedSourceId }}
                </h2>
                <Badge variant="secondary" class="text-[10px] uppercase">
                  {{ sourceForm.api_style }}
                </Badge>
              </div>
              <div class="flex items-center gap-2">
                <Button variant="outline" size="xs" :loading="savingSource" @click="saveSource(false)">
                  {{ t('common.save') }}
                </Button>
                <Button
                  size="xs"
                  :loading="savingSource || fetchingModels"
                  @click="saveSource(true)"
                >
                  <RefreshCw v-if="!fetchingModels" class="size-3.5" />
                  <span>{{ t('models.saveAndFetch') }}</span>
                </Button>
                <Button
                  variant="ghost"
                  size="icon-xs"
                  :title="t('models.deleteProvider')"
                  @click="requestDeleteCurrentSource"
                >
                  <Trash2 class="size-3.5 text-destructive" />
                </Button>
              </div>
            </div>

            <div class="grid gap-3.5 sm:grid-cols-2">
              <div class="space-y-1.5">
                <Label>{{ t('models.providerId') }}</Label>
                <Input v-model="sourceIdInput" :disabled="!isNewSource" placeholder="openai / claude" />
              </div>

              <div class="space-y-1.5">
                <Label>{{ t('models.apiStyle') }}</Label>
                <Select
                  :model-value="sourceForm.api_style"
                  @update:model-value="sourceForm.api_style = $event as ApiStyle"
                >
                  <SelectTrigger>
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem v-for="s in apiStyles" :key="s.value" :value="s.value">
                      {{ s.label }}
                    </SelectItem>
                  </SelectContent>
                </Select>
              </div>

              <div class="space-y-1.5 sm:col-span-2">
                <Label>{{ t('models.baseUrl') }}</Label>
                <Input v-model="sourceForm.base_url" placeholder="https://api.openai.com/v1" />
              </div>

              <div class="space-y-1.5">
                <Label>{{ t('models.apiKey') }}</Label>
                <div class="relative flex items-center">
                  <Input
                    v-model="sourceForm.api_key"
                    :type="showApiKey ? 'text' : 'password'"
                    placeholder="sk-..."
                    class="pr-9"
                  />
                  <Button
                    variant="ghost"
                    size="icon-xs"
                    class="absolute right-1"
                    @click="showApiKey = !showApiKey"
                  >
                    <EyeOff v-if="showApiKey" class="size-3.5 text-muted-foreground" />
                    <Eye v-else class="size-3.5 text-muted-foreground" />
                  </Button>
                </div>
              </div>

              <div class="space-y-1.5">
                <Label>{{ t('models.temperatureOpt') }}</Label>
                <Input v-model="sourceTempStr" type="number" step="0.1" placeholder="0.3" />
              </div>
            </div>
          </Card>

          <Card class="overflow-hidden">
            <div class="p-5">
              <div class="mb-3 flex flex-wrap items-center justify-between gap-2">
                <div class="flex items-center gap-2">
                  <h3 class="text-sm font-semibold">{{ t('models.configuredModels') }}</h3>
                  <Badge variant="secondary" class="text-[10px]">
                    {{ configuredModelsForSource.length }}
                  </Badge>
                </div>

                <div class="flex items-center gap-1.5">
                  <Input
                    v-model="manualModelId"
                    :placeholder="t('models.manualModelPlaceholder')"
                    class="h-8 w-52 text-xs"
                    @keydown.enter.prevent="addModelToSource(manualModelId)"
                  />
                  <Button
                    variant="secondary"
                    size="xs"
                    :disabled="!manualModelId.trim()"
                    @click="addModelToSource(manualModelId)"
                  >
                    <Plus class="size-3.5" />
                    <span>{{ t('common.add') }}</span>
                  </Button>
                </div>
              </div>

              <div
                v-if="configuredModelsForSource.length === 0"
                class="rounded-md border border-dashed border-border p-5 text-center text-xs text-muted-foreground"
              >
                {{ t('models.emptyConfiguredModels') }}
              </div>

              <div v-else class="divide-y divide-border rounded-md border border-border">
                <div
                  v-for="item in configuredModelsForSource"
                  :key="item.id"
                  class="flex flex-wrap items-center justify-between gap-2 px-3 py-2 text-xs"
                >
                  <div class="flex min-w-0 flex-wrap items-center gap-1.5">
                    <span class="truncate font-mono font-medium">{{ item.config.model }}</span>
                    <Badge
                      v-if="store.preferences.default_llm_provider === item.id"
                      variant="default"
                      class="px-1.5 py-0 text-[10px]"
                    >
                      {{ t('common.default') }}
                    </Badge>

                    <!-- Interactive Capability Toggles -->
                    <Button
                      :variant="getCaps(item.config).text ? 'secondary' : 'ghost'"
                      size="xs"
                      class="h-5 gap-1 px-1.5 text-[10px]"
                      :class="getCaps(item.config).text ? 'text-foreground' : 'text-muted-foreground/50'"
                      :title="t('models.capTextDesc')"
                      @click="toggleCapability(item.id, 'text')"
                    >
                      <MessageSquare class="size-2.5" />
                      <span>{{ t('models.capText') }}</span>
                    </Button>
                    <Button
                      :variant="getCaps(item.config).vision ? 'secondary' : 'ghost'"
                      size="xs"
                      class="h-5 gap-1 px-1.5 text-[10px]"
                      :class="getCaps(item.config).vision ? 'text-foreground ring-1 ring-foreground/20' : 'text-muted-foreground/50'"
                      :title="t('models.capVisionDesc')"
                      @click="toggleCapability(item.id, 'vision')"
                    >
                      <ImageIcon class="size-2.5" />
                      <span>{{ t('models.capVision') }}</span>
                    </Button>
                    <Button
                      :variant="getCaps(item.config).audio ? 'secondary' : 'ghost'"
                      size="xs"
                      class="h-5 gap-1 px-1.5 text-[10px]"
                      :class="getCaps(item.config).audio ? 'text-foreground' : 'text-muted-foreground/50'"
                      :title="t('models.capAudioDesc')"
                      @click="toggleCapability(item.id, 'audio')"
                    >
                      <Mic class="size-2.5" />
                      <span>{{ t('models.capAudio') }}</span>
                    </Button>
                    <Button
                      :variant="getCaps(item.config).reasoning ? 'secondary' : 'ghost'"
                      size="xs"
                      class="h-5 gap-1 px-1.5 text-[10px]"
                      :class="getCaps(item.config).reasoning ? 'text-foreground' : 'text-muted-foreground/50'"
                      :title="t('models.capReasoningDesc')"
                      @click="toggleCapability(item.id, 'reasoning')"
                    >
                      <Brain class="size-2.5" />
                      <span>{{ t('models.capReasoning') }}</span>
                    </Button>

                    <Badge
                      v-if="testResults[item.id]"
                      :variant="testResults[item.id].ok ? 'success' : 'destructive'"
                      class="max-w-44 truncate px-1.5 py-0 text-[10px]"
                    >
                      {{ testResults[item.id].detail }}
                    </Badge>
                  </div>

                  <div class="flex items-center gap-1">
                    <Button
                      variant="ghost"
                      size="icon-xs"
                      :title="t('models.configCapabilities')"
                      @click="openModelCapDialog(item.id)"
                    >
                      <SlidersHorizontal class="size-3.5" />
                    </Button>
                    <Button
                      v-if="store.preferences.default_llm_provider !== item.id"
                      variant="ghost"
                      size="xs"
                      class="h-7 px-2 text-[11px]"
                      @click="store.savePreferences({ default_llm_provider: item.id })"
                    >
                      <Star class="size-3" />
                      <span>{{ t('common.default') }}</span>
                    </Button>
                    <Button
                      variant="outline"
                      size="xs"
                      class="h-7 px-2 text-[11px]"
                      :loading="testingInstanceId === item.id"
                      @click="testInstance(item.id)"
                    >
                      <Zap v-if="testingInstanceId !== item.id" class="size-3" />
                      <span>{{ t('common.test') }}</span>
                    </Button>
                    <Button
                      variant="ghost"
                      size="icon-xs"
                      :title="t('models.removeModel')"
                      @click="removeModelInstance(item.id)"
                    >
                      <Minus class="size-3.5 text-destructive" />
                    </Button>
                  </div>
                </div>
              </div>
            </div>

            <Separator />

            <div class="bg-muted/20 p-5">
              <div class="mb-3 flex flex-wrap items-center justify-between gap-2">
                <div class="flex items-center gap-2">
                  <h3 class="text-sm font-semibold">{{ t('models.availableModels') }}</h3>
                  <Badge v-if="availableModels.length > 0" variant="outline" class="text-[10px]">
                    {{ filteredAvailableModels.length }}/{{ availableModels.length }}
                  </Badge>
                </div>

                <div class="flex items-center gap-2">
                  <div class="relative flex items-center">
                    <Search class="pointer-events-none absolute left-2.5 size-3.5 text-muted-foreground" />
                    <Input
                      v-model="availableSearch"
                      :placeholder="t('models.filterModels')"
                      class="h-8 w-52 pl-8 text-xs"
                    />
                  </div>
                  <Button
                    variant="outline"
                    size="xs"
                    :loading="fetchingModels"
                    @click="fetchAvailableModels"
                  >
                    <RefreshCw v-if="!fetchingModels" class="size-3.5" />
                    <span>{{ t('models.fetchModels') }}</span>
                  </Button>
                </div>
              </div>

              <div
                v-if="availableModels.length === 0"
                class="rounded-md border border-dashed border-border p-5 text-center text-xs text-muted-foreground"
              >
                {{ t('models.emptyAvailableModels') }}
              </div>

              <div v-else class="grid max-h-72 gap-1.5 overflow-y-auto pr-1 sm:grid-cols-2">
                <div
                  v-for="m in filteredAvailableModels"
                  :key="m"
                  class="flex items-center justify-between gap-2 rounded-md border border-border bg-background px-2.5 py-1.5 text-xs"
                >
                  <span class="truncate font-mono" :title="m">{{ m }}</span>
                  <Button
                    :variant="configuredModelNameSet.has(m) ? 'secondary' : 'outline'"
                    size="icon-xs"
                    class="size-6 shrink-0"
                    :title="configuredModelNameSet.has(m) ? t('models.removeModel') : t('common.add')"
                    @click="toggleModelFromAvailable(m)"
                  >
                    <Check v-if="configuredModelNameSet.has(m)" class="size-3.5 text-success" />
                    <Plus v-else class="size-3.5" />
                  </Button>
                </div>
              </div>
            </div>
          </Card>
        </div>
      </div>

      <div v-else class="flex flex-1 flex-col items-center justify-center gap-3 text-muted-foreground">
        <Server class="size-10 opacity-35" />
        <Button size="sm" @click="showPresetDialog = true">
          <Plus class="size-4" />
          <span>{{ t('models.addProvider') }}</span>
        </Button>
      </div>
    </div>

    <!-- =================================================================== -->
    <!-- Tab 2: ASR (Remote API Grid + Local Offline Grid)                   -->
    <!-- =================================================================== -->
    <div v-else-if="activeTab === 'asr'" class="flex-1 overflow-y-auto p-6">
      <div class="mx-auto max-w-5xl space-y-6">
        <!-- Remote ASR Section (AstrBot Grid Mode) -->
        <section class="space-y-3">
          <div class="flex items-center justify-between">
            <div class="flex items-center gap-2">
              <h2 class="text-sm font-semibold">{{ t('models.remoteAsrTitle') }}</h2>
              <Badge variant="secondary" class="text-[10px]">{{ asrNames.length }}</Badge>
            </div>
            <Button size="xs" @click="openNewAsrDialog">
              <Plus class="size-3.5" />
              <span>{{ t('models.addRemoteAsr') }}</span>
            </Button>
          </div>

          <Card
            v-if="asrNames.length === 0"
            class="border-dashed p-6 text-center text-xs text-muted-foreground"
          >
            {{ t('models.emptyRemoteAsr') }}
          </Card>

          <div v-else class="grid gap-3 md:grid-cols-2 lg:grid-cols-3">
            <Card v-for="name in asrNames" :key="name" class="flex flex-col justify-between p-4">
              <div>
                <div class="flex items-center justify-between gap-2">
                  <span class="truncate text-sm font-semibold">{{ name }}</span>
                  <Badge
                    v-if="store.preferences.default_asr_provider === name"
                    variant="default"
                    class="px-1.5 py-0 text-[10px]"
                  >
                    {{ t('common.default') }}
                  </Badge>
                </div>
                <p class="mt-1.5 truncate font-mono text-xs text-muted-foreground">
                  {{ store.asrProviders[name]?.model }}
                </p>
                <p class="mt-0.5 truncate text-[11px] text-muted-foreground">
                  {{ store.asrProviders[name]?.base_url }}
                </p>
              </div>

              <div class="mt-3 flex flex-wrap items-center gap-1.5">
                <Button
                  v-if="store.preferences.default_asr_provider !== name"
                  variant="ghost"
                  size="xs"
                  class="h-7 px-2 text-[11px]"
                  @click="store.savePreferences({ default_asr_provider: name })"
                >
                  <Star class="size-3" />
                  <span>{{ t('common.default') }}</span>
                </Button>
                <Button variant="outline" size="xs" class="h-7 px-2 text-[11px]" @click="testAsr(name)">
                  <Zap class="size-3" />
                  <span>{{ t('common.test') }}</span>
                </Button>
                <Button variant="outline" size="xs" class="h-7 px-2 text-[11px]" @click="openEditAsrDialog(name)">
                  <Pencil class="size-3" />
                  <span>{{ t('common.edit') }}</span>
                </Button>
                <Button
                  variant="ghost"
                  size="icon-xs"
                  class="ml-auto"
                  @click="requestRemoveAsr(name)"
                >
                  <Trash2 class="size-3.5 text-destructive" />
                </Button>
              </div>
            </Card>
          </div>
        </section>

        <Separator />

        <!-- Local ASR Section -->
        <section class="space-y-3">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex items-center gap-2">
              <h2 class="text-sm font-semibold">{{ t('models.localAsrTitle') }}</h2>
              <Badge variant="secondary" class="text-[10px]">
                {{ localAsrModels.filter((m) => m.downloaded).length }}/{{ localAsrModels.length }}
              </Badge>
            </div>
            <div class="relative flex items-center">
              <Search class="pointer-events-none absolute left-2.5 size-3.5 text-muted-foreground" />
              <Input v-model="asrSearch" :placeholder="t('models.searchAsrPlaceholder')" class="h-8 w-56 pl-8 text-xs" />
            </div>
          </div>

          <div class="grid gap-3 md:grid-cols-2 lg:grid-cols-3">
            <Card v-for="m in localAsrModels" :key="m.id" class="flex flex-col justify-between p-4">
              <div>
                <div class="flex items-center justify-between gap-2">
                  <div class="flex flex-wrap items-center gap-1.5">
                    <span class="text-sm font-semibold">{{ m.id }}</span>
                    <Badge variant="secondary" class="text-[10px] uppercase">{{ m.engine }}</Badge>
                    <Badge
                      v-if="store.preferences.default_local_asr_model === m.id"
                      variant="default"
                      class="px-1.5 py-0 text-[10px]"
                    >
                      {{ t('common.default') }}
                    </Badge>
                  </div>
                  <Badge v-if="m.downloaded" variant="success" class="gap-1">
                    <CheckCircle2 class="size-3" />
                    {{ formatBytes(m.disk_bytes) }}
                  </Badge>
                </div>
                <div class="mt-2 flex flex-wrap gap-2.5 text-[11px] text-muted-foreground">
                  <span v-if="m.size_label">{{ m.size_label }}</span>
                  <span v-if="m.ram_mb">RAM {{ m.ram_mb }}MB</span>
                  <span v-if="formatLanguages(m.language_support)">{{ formatLanguages(m.language_support) }}</span>
                </div>
              </div>

              <div class="mt-3">
                <div v-if="store.modelDownloads[m.id]?.status === 'downloading'" class="space-y-1.5">
                  <div class="flex items-center justify-between text-xs">
                    <span class="text-muted-foreground">{{ store.modelDownloads[m.id].progress }}%</span>
                    <Button variant="ghost" size="xs" class="h-6 text-destructive" @click="cancelDownload(m.id)">
                      <X class="size-3" /> {{ t('common.cancel') }}
                    </Button>
                  </div>
                  <Progress :model-value="store.modelDownloads[m.id].progress" />
                </div>

                <div v-else class="flex items-center gap-1.5">
                  <Button v-if="!m.downloaded" size="xs" @click="downloadModel(m.id)">
                    <Download class="size-3.5" />
                    <span>{{ t('common.download') }}</span>
                  </Button>
                  <Button v-else variant="outline" size="xs" class="text-destructive" @click="requestDeleteModel(m.id)">
                    <Trash2 class="size-3.5" />
                    <span>{{ t('common.delete') }}</span>
                  </Button>
                  <Button
                    v-if="store.preferences.default_local_asr_model !== m.id"
                    variant="ghost"
                    size="xs"
                    class="ml-auto text-[11px]"
                    @click="store.savePreferences({ default_local_asr_model: m.id })"
                  >
                    <Star class="size-3" />
                    <span>{{ t('common.setDefault') }}</span>
                  </Button>
                </div>
              </div>
            </Card>
          </div>
        </section>
      </div>
    </div>

    <!-- =================================================================== -->
    <!-- Tab 3: Subtitle OCR (Remote Vision LLMs + Local Offline OCR)        -->
    <!-- =================================================================== -->
    <div v-else-if="activeTab === 'ocr'" class="flex-1 overflow-y-auto p-6">
      <div class="mx-auto max-w-5xl space-y-6">
        <!-- Remote Vision LLM Models for OCR -->
        <section class="space-y-3">
          <div class="flex items-center justify-between">
            <div class="flex items-center gap-2">
              <h2 class="text-sm font-semibold">{{ t('models.remoteVisionTitle') }}</h2>
              <Badge variant="secondary" class="text-[10px]">{{ visionModels.length }}</Badge>
            </div>
            <Button variant="outline" size="xs" @click="activeTab = 'llm'">
              <Plus class="size-3.5" />
              <span>{{ t('models.goMarkVision') }}</span>
            </Button>
          </div>

          <Card
            v-if="visionModels.length === 0"
            class="border-dashed p-6 text-center text-xs text-muted-foreground"
          >
            {{ t('models.emptyVisionModels') }}
          </Card>

          <div v-else class="grid gap-3 md:grid-cols-2 lg:grid-cols-3">
            <Card v-for="item in visionModels" :key="item.id" class="flex flex-col justify-between p-4">
              <div>
                <div class="flex items-center justify-between gap-2">
                  <span class="truncate font-mono text-sm font-semibold">{{ item.config.model }}</span>
                  <Badge
                    v-if="store.preferences.default_remote_ocr_provider === item.id"
                    variant="default"
                    class="px-1.5 py-0 text-[10px]"
                  >
                    {{ t('common.default') }}
                  </Badge>
                </div>
                <div class="mt-1.5 flex items-center gap-1.5 text-[11px] text-muted-foreground">
                  <Badge variant="secondary" class="text-[10px]">
                    {{ item.config.source_id || item.id.split('/')[0] }}
                  </Badge>
                  <Badge variant="outline" class="gap-1 text-[10px]">
                    <ImageIcon class="size-2.5" /> {{ t('models.capVision') }}
                  </Badge>
                </div>
              </div>

              <div class="mt-3 flex items-center gap-1.5">
                <Button
                  v-if="store.preferences.default_remote_ocr_provider !== item.id"
                  variant="ghost"
                  size="xs"
                  class="h-7 px-2 text-[11px]"
                  @click="store.savePreferences({ default_remote_ocr_provider: item.id })"
                >
                  <Star class="size-3" />
                  <span>{{ t('common.setDefault') }}</span>
                </Button>
                <Button
                  variant="outline"
                  size="xs"
                  class="h-7 px-2 text-[11px]"
                  :loading="testingInstanceId === item.id"
                  @click="testInstance(item.id)"
                >
                  <Zap v-if="testingInstanceId !== item.id" class="size-3" />
                  <span>{{ t('common.test') }}</span>
                </Button>
                <Button
                  variant="ghost"
                  size="icon-xs"
                  class="ml-auto"
                  :title="t('models.configCapabilities')"
                  @click="openModelCapDialog(item.id)"
                >
                  <SlidersHorizontal class="size-3.5" />
                </Button>
              </div>
            </Card>
          </div>
        </section>

        <Separator />

        <!-- Local Offline OCR Models -->
        <section class="space-y-4">
          <div class="flex flex-wrap items-center justify-between gap-3">
            <div class="flex items-center gap-3">
              <h2 class="text-sm font-semibold">{{ t('models.localOcrTitle') }}</h2>
              <Tabs
                :model-value="ocrRoleFilter"
                @update:model-value="ocrRoleFilter = $event as 'all' | 'rec' | 'det'"
              >
                <TabsList>
                  <TabsTrigger value="all">{{ t('common.all') }} ({{ store.models.filter((m) => m.category === 'ocr').length }})</TabsTrigger>
                  <TabsTrigger value="rec">{{ t('models.ocrRoleRec') }} ({{ store.models.filter((m) => m.category === 'ocr' && m.role === 'rec').length }})</TabsTrigger>
                  <TabsTrigger value="det">{{ t('models.ocrRoleDet') }} ({{ store.models.filter((m) => m.category === 'ocr' && m.role === 'det').length }})</TabsTrigger>
                </TabsList>
              </Tabs>
            </div>

            <div class="relative flex items-center">
              <Search class="pointer-events-none absolute left-2.5 size-3.5 text-muted-foreground" />
              <Input v-model="ocrSearch" :placeholder="t('models.searchOcrPlaceholder')" class="h-8 w-52 pl-8 text-xs" />
            </div>
          </div>

          <div class="grid gap-3 md:grid-cols-2 lg:grid-cols-3">
            <Card v-for="m in localOcrModels" :key="m.id" class="flex flex-col justify-between p-4">
              <div>
                <div class="flex items-center justify-between gap-2">
                  <div class="flex flex-wrap items-center gap-1.5">
                    <span class="text-sm font-semibold">{{ m.id }}</span>
                    <Badge variant="secondary" class="text-[10px] uppercase">{{ m.engine }}</Badge>
                    <Badge v-if="m.role" variant="outline" class="text-[10px]">
                      {{ m.role === 'det' ? t('models.ocrRoleDet') : t('models.ocrRoleRec') }}
                    </Badge>
                    <Badge
                      v-if="m.role === 'rec' && store.preferences.default_local_ocr_model === m.id"
                      variant="default"
                      class="px-1.5 py-0 text-[10px]"
                    >
                      {{ t('common.default') }}
                    </Badge>
                  </div>
                  <Badge v-if="m.downloaded" variant="success" class="gap-1">
                    <CheckCircle2 class="size-3" />
                    {{ formatBytes(m.disk_bytes) }}
                  </Badge>
                </div>
                <div class="mt-2 flex flex-wrap gap-2.5 text-[11px] text-muted-foreground">
                  <span v-if="m.size_label">{{ m.size_label }}</span>
                  <span v-if="m.ram_mb">RAM {{ m.ram_mb }}MB</span>
                  <span v-if="formatLanguages(m.language_support)">{{ formatLanguages(m.language_support) }}</span>
                </div>
              </div>

              <div class="mt-3">
                <div v-if="store.modelDownloads[m.id]?.status === 'downloading'" class="space-y-1.5">
                  <div class="flex items-center justify-between text-xs">
                    <span class="text-muted-foreground">{{ store.modelDownloads[m.id].progress }}%</span>
                    <Button variant="ghost" size="xs" class="h-6 text-destructive" @click="cancelDownload(m.id)">
                      <X class="size-3" /> {{ t('common.cancel') }}
                    </Button>
                  </div>
                  <Progress :model-value="store.modelDownloads[m.id].progress" />
                </div>

                <div v-else class="flex items-center gap-1.5">
                  <Button v-if="!m.downloaded" size="xs" @click="downloadModel(m.id)">
                    <Download class="size-3.5" />
                    <span>{{ t('common.download') }}</span>
                  </Button>
                  <Button v-else variant="outline" size="xs" class="text-destructive" @click="requestDeleteModel(m.id)">
                    <Trash2 class="size-3.5" />
                    <span>{{ t('common.delete') }}</span>
                  </Button>
                  <Button
                    v-if="m.role === 'rec' && store.preferences.default_local_ocr_model !== m.id"
                    variant="ghost"
                    size="xs"
                    class="ml-auto text-[11px]"
                    @click="store.savePreferences({ default_local_ocr_model: m.id })"
                  >
                    <Star class="size-3" />
                    <span>{{ t('common.setDefault') }}</span>
                  </Button>
                </div>
              </div>
            </Card>
          </div>
        </section>
      </div>
    </div>

    <!-- =================================================================== -->
    <!-- Tab 4: Speaker Diarization Models (Grid Mode)                       -->
    <!-- =================================================================== -->
    <div v-else class="flex-1 overflow-y-auto p-6">
      <div class="mx-auto max-w-5xl">
        <div class="grid gap-3 md:grid-cols-2">
          <Card v-for="m in diarizeModels" :key="m.id" class="flex flex-col justify-between p-4">
            <div>
              <div class="flex items-center justify-between gap-2">
                <div class="flex items-center gap-2">
                  <span class="text-sm font-semibold">{{ m.id }}</span>
                  <Badge variant="secondary" class="text-[10px] uppercase">{{ m.engine }}</Badge>
                </div>
                <Badge v-if="m.downloaded" variant="success" class="gap-1">
                  <CheckCircle2 class="size-3" />
                  {{ formatBytes(m.disk_bytes) }}
                </Badge>
              </div>
              <div class="mt-2 flex flex-wrap gap-2.5 text-[11px] text-muted-foreground">
                <span v-if="m.size_label">{{ m.size_label }}</span>
                <span v-if="m.ram_mb">RAM {{ m.ram_mb }}MB</span>
              </div>
            </div>

            <div class="mt-3">
              <div v-if="store.modelDownloads[m.id]?.status === 'downloading'" class="space-y-1.5">
                <div class="flex items-center justify-between text-xs">
                  <span class="text-muted-foreground">{{ store.modelDownloads[m.id].progress }}%</span>
                  <Button variant="ghost" size="xs" class="h-6 text-destructive" @click="cancelDownload(m.id)">
                    <X class="size-3" /> {{ t('common.cancel') }}
                  </Button>
                </div>
                <Progress :model-value="store.modelDownloads[m.id].progress" />
              </div>

              <div v-else class="flex items-center gap-2">
                <Button v-if="!m.downloaded" size="xs" @click="downloadModel(m.id)">
                  <Download class="size-3.5" />
                  <span>{{ t('common.download') }}</span>
                </Button>
                <Button v-else variant="outline" size="xs" class="text-destructive" @click="requestDeleteModel(m.id)">
                  <Trash2 class="size-3.5" />
                  <span>{{ t('common.delete') }}</span>
                </Button>
              </div>
            </div>
          </Card>
        </div>
      </div>
    </div>

    <!-- Model Capability & Parameter Config Dialog -->
    <Dialog
      v-model:open="showModelCapDialog"
      :title="t('models.capDialogTitle', { id: editingInstanceId ?? '' })"
    >
      <div class="space-y-4">
        <div class="divide-y divide-border rounded-lg border border-border">
          <div class="flex items-center justify-between px-3.5 py-2.5 text-xs">
            <div class="flex items-center gap-2">
              <MessageSquare class="size-3.5 text-muted-foreground" />
              <span>{{ t('models.capTextDesc') }}</span>
            </div>
            <Switch v-model="editingModelForm.capabilities.text" />
          </div>
          <div class="flex items-center justify-between px-3.5 py-2.5 text-xs">
            <div class="flex items-center gap-2">
              <ImageIcon class="size-3.5 text-muted-foreground" />
              <span>{{ t('models.capVisionDesc') }}</span>
            </div>
            <Switch v-model="editingModelForm.capabilities.vision" />
          </div>
          <div class="flex items-center justify-between px-3.5 py-2.5 text-xs">
            <div class="flex items-center gap-2">
              <Mic class="size-3.5 text-muted-foreground" />
              <span>{{ t('models.capAudioDesc') }}</span>
            </div>
            <Switch v-model="editingModelForm.capabilities.audio" />
          </div>
          <div class="flex items-center justify-between px-3.5 py-2.5 text-xs">
            <div class="flex items-center gap-2">
              <Brain class="size-3.5 text-muted-foreground" />
              <span>{{ t('models.capReasoningDesc') }}</span>
            </div>
            <Switch v-model="editingModelForm.capabilities.reasoning" />
          </div>
        </div>

        <div class="grid grid-cols-3 gap-3">
          <div class="space-y-1.5">
            <Label>Temperature</Label>
            <Input v-model="editingModelForm.temperature" type="number" step="0.1" :placeholder="t('common.default')" />
          </div>
          <div class="space-y-1.5">
            <Label>Top P</Label>
            <Input v-model="editingModelForm.top_p" type="number" step="0.05" :placeholder="t('common.default')" />
          </div>
          <div class="space-y-1.5">
            <Label>Top K</Label>
            <Input v-model="editingModelForm.top_k" type="number" step="1" :placeholder="t('common.default')" />
          </div>
        </div>
      </div>

      <div class="flex justify-end gap-2 pt-2">
        <Button variant="outline" size="sm" @click="showModelCapDialog = false">{{ t('common.cancel') }}</Button>
        <Button size="sm" @click="saveModelCapabilities">{{ t('common.save') }}</Button>
      </div>
    </Dialog>

    <!-- LLM Preset Picker Dialog -->
    <Dialog v-model:open="showPresetDialog" :title="t('models.chooseLlmPreset')">
      <div class="grid gap-2 sm:grid-cols-2">
        <Card
          v-for="p in llmPresets"
          :key="p.id"
          class="cursor-pointer p-3 transition hover:border-foreground/40 hover:bg-accent/40"
          @click="startNewFromPreset(p)"
        >
          <div class="text-sm font-medium">{{ p.label }}</div>
          <div class="mt-0.5 text-[11px] text-muted-foreground">{{ p.hint }}</div>
        </Card>
      </div>
    </Dialog>

    <!-- Remote ASR Create/Edit Dialog (AstrBot Grid Mode Modal) -->
    <Dialog v-model:open="showAsrDialog" :title="editingAsrExisting ? t('models.editRemoteAsr', { name: asrName }) : t('models.addRemoteAsr')">
      <div class="space-y-3.5">
        <div v-if="!editingAsrExisting" class="flex flex-wrap gap-1.5">
          <Button
            v-for="p in asrPresets"
            :key="p.id"
            variant="outline"
            size="xs"
            @click="applyAsrPreset(p)"
          >
            {{ p.label }}
          </Button>
        </div>

        <div class="grid gap-3 sm:grid-cols-2">
          <div class="space-y-1.5">
            <Label>{{ t('common.name') }}</Label>
            <Input v-model="asrName" :disabled="editingAsrExisting" placeholder="openai-whisper" />
          </div>
          <div class="space-y-1.5">
            <Label>{{ t('models.modelId') }}</Label>
            <Input v-model="asrForm.model" placeholder="whisper-1" />
          </div>
        </div>

        <div class="space-y-1.5">
          <Label>{{ t('models.baseUrl') }}</Label>
          <Input v-model="asrForm.base_url" placeholder="https://api.openai.com/v1" />
        </div>

        <div class="space-y-1.5">
          <Label>{{ t('models.apiKey') }}</Label>
          <div class="relative flex items-center">
            <Input
              v-model="asrForm.api_key"
              :type="showAsrKey ? 'text' : 'password'"
              placeholder="sk-..."
              class="pr-9"
            />
            <Button
              variant="ghost"
              size="icon-xs"
              class="absolute right-1"
              @click="showAsrKey = !showAsrKey"
            >
              <EyeOff v-if="showAsrKey" class="size-3.5 text-muted-foreground" />
              <Eye v-else class="size-3.5 text-muted-foreground" />
            </Button>
          </div>
        </div>

        <div class="space-y-1.5">
          <Label>{{ t('models.promptOpt') }}</Label>
          <Input v-model="asrPromptStr" />
        </div>
      </div>

      <div class="flex justify-end gap-2 pt-2">
        <Button variant="outline" size="sm" @click="showAsrDialog = false">{{ t('common.cancel') }}</Button>
        <Button size="sm" @click="saveAsr">{{ t('common.save') }}</Button>
      </div>
    </Dialog>

    <ConfirmDialog
      v-model:open="confirmDialog.open"
      :title="confirmDialog.title"
      :description="confirmDialog.description"
      :loading="confirmingAction"
      @confirm="runConfirmedAction"
    />
  </div>
</template>
