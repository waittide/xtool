<script setup lang="ts">
import {
  Check,
  CheckCircle2,
  Cloud,
  Cpu,
  Download,
  Eye,
  EyeOff,
  Minus,
  Plus,
  RefreshCw,
  Search,
  Server,
  Star,
  Trash2,
  X,
  Zap,
} from 'lucide-vue-next'
import { computed, onMounted, ref, watch } from 'vue'
import {
  Badge,
  Button,
  Card,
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
  Tabs,
  TabsList,
  TabsTrigger,
} from '@/components/ui'
import { api } from '@/lib/api'
import { useSystemStore } from '@/stores/system'
import type { ApiStyle, AsrProviderConfig, LlmConfig, LlmSourceConfig } from '@/types/api'

const store = useSystemStore()
const activeTab = ref<'llm' | 'asr' | 'local'>('llm')

// =========================================================================
// LLM Workbench (AstrBot Source -> Models two-tier architecture)
// =========================================================================

interface LlmPreset {
  id: string
  label: string
  api_style: ApiStyle
  base_url: string
  hint: string
}

const llmPresets: LlmPreset[] = [
  {
    id: 'openai',
    label: 'OpenAI',
    api_style: 'completion',
    base_url: 'https://api.openai.com/v1',
    hint: 'Chat Completions / Responses',
  },
  {
    id: 'anthropic',
    label: 'Anthropic Claude',
    api_style: 'message',
    base_url: 'https://api.anthropic.com/v1',
    hint: 'Messages API',
  },
  {
    id: 'deepseek',
    label: 'DeepSeek',
    api_style: 'completion',
    base_url: 'https://api.deepseek.com/v1',
    hint: 'OpenAI 兼容',
  },
  {
    id: 'gemini',
    label: 'Google Gemini',
    api_style: 'completion',
    base_url: 'https://generativelanguage.googleapis.com/v1beta/openai',
    hint: 'OpenAI 兼容',
  },
  {
    id: 'openrouter',
    label: 'OpenRouter',
    api_style: 'completion',
    base_url: 'https://openrouter.ai/api/v1',
    hint: '多模型聚合',
  },
  {
    id: 'siliconflow',
    label: 'SiliconFlow',
    api_style: 'completion',
    base_url: 'https://api.siliconflow.cn/v1',
    hint: 'OpenAI 兼容',
  },
  {
    id: 'ollama',
    label: 'Ollama (本地)',
    api_style: 'completion',
    base_url: 'http://127.0.0.1:11434/v1',
    hint: '本地服务',
  },
  {
    id: 'custom',
    label: '自定义提供商',
    api_style: 'completion',
    base_url: '',
    hint: '任意兼容接口',
  },
]

const apiStyles: Array<{ value: ApiStyle; label: string }> = [
  { value: 'completion', label: 'OpenAI Chat Completions' },
  { value: 'response', label: 'OpenAI Responses' },
  { value: 'message', label: 'Anthropic Messages' },
]

// Merge explicit llmSources + any legacy standalone llmProviders without a source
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

function instanceBelongsToSource(key: string, cfg: LlmConfig, srcId: string): boolean {
  if (cfg.source_id) return cfg.source_id === srcId
  return key === srcId || key.startsWith(`${srcId}/`)
}

function sourceModelCount(srcId: string): number {
  return Object.entries(store.llmProviders).filter(([k, v]) =>
    instanceBelongsToSource(k, v, srcId),
  ).length
}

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

const currentSourceKey = computed(() =>
  isNewSource.value ? sourceIdInput.value.trim() : (selectedSourceId.value ?? ''),
)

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
    store.notify('请输入提供商 ID', 'error')
    return false
  }
  if (!sourceForm.value.base_url.trim()) {
    store.notify('请输入 Base URL', 'error')
    return false
  }
  savingSource.value = true
  try {
    await api.upsertLlmSource(id, sourceForm.value)
    await store.refreshProviders()
    isNewSource.value = false
    selectedSourceId.value = id
    store.notify(`已保存提供商 ${id}`, 'success')
    if (andFetchModels) {
      await fetchAvailableModels()
    }
    return true
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '保存失败', 'error')
    return false
  } finally {
    savingSource.value = false
  }
}

async function fetchAvailableModels() {
  if (!sourceForm.value.base_url.trim()) {
    store.notify('请先填写 Base URL', 'error')
    return
  }
  fetchingModels.value = true
  try {
    const res = await api.probeLlmSourceModels({
      api_style: sourceForm.value.api_style,
      base_url: sourceForm.value.base_url.trim(),
      api_key: sourceForm.value.api_key,
    })
    availableModels.value = res.models
    store.notify(`获取到 ${res.models.length} 个可用模型`, 'success')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '获取模型失败', 'error')
  } finally {
    fetchingModels.value = false
  }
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
    store.notify(`已删除提供商 ${id}`, 'info')
    if (llmSourceIds.value.length > 0) {
      selectLlmSource(llmSourceIds.value[0])
    } else {
      selectedSourceId.value = null
      isNewSource.value = false
    }
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '删除失败', 'error')
  }
}

async function addModelToSource(modelName: string) {
  const cleanModel = modelName.trim()
  if (!cleanModel) return
  // Ensure source is saved first if still editing a new unsaved source
  if (isNewSource.value || !store.llmSources[currentSourceKey.value]) {
    const ok = await saveSource(false)
    if (!ok) return
  }
  const sid = currentSourceKey.value
  const instanceId = `${sid}/${cleanModel}`
  const cfg: LlmConfig = {
    api_style: sourceForm.value.api_style,
    base_url: sourceForm.value.base_url.trim(),
    api_key: sourceForm.value.api_key,
    model: cleanModel,
    source_id: sid,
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
    manualModelId.value = ''
    store.notify(`已添加模型 ${cleanModel}`, 'success')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '添加模型失败', 'error')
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
    store.notify(`已移除 ${instanceId}`, 'info')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '移除失败', 'error')
  }
}

async function toggleModelFromAvailable(modelName: string) {
  const existing = configuredModelsForSource.value.find((m) => m.config.model === modelName)
  if (existing) {
    await removeModelInstance(existing.id)
  } else {
    await addModelToSource(modelName)
  }
}

async function testInstance(instanceId: string) {
  testingInstanceId.value = instanceId
  try {
    const res = await api.testLlmInstance(instanceId)
    testResults.value = {
      ...testResults.value,
      [instanceId]: { ok: res.ok, detail: res.detail },
    }
    store.notify(res.ok ? `${instanceId}: ${res.detail}` : `测试失败: ${res.detail}`, res.ok ? 'success' : 'error')
  } catch (err) {
    const msg = err instanceof Error ? err.message : '测试失败'
    testResults.value = {
      ...testResults.value,
      [instanceId]: { ok: false, detail: msg },
    }
    store.notify(msg, 'error')
  } finally {
    testingInstanceId.value = null
  }
}

// =========================================================================
// Remote ASR Workbench
// =========================================================================

const asrPresets = [
  { id: 'openai-whisper', label: 'OpenAI Whisper', base_url: 'https://api.openai.com/v1', model: 'whisper-1' },
  { id: 'groq-whisper', label: 'Groq Whisper', base_url: 'https://api.groq.com/openai/v1', model: 'whisper-large-v3-turbo' },
  { id: 'siliconflow-asr', label: 'SiliconFlow', base_url: 'https://api.siliconflow.cn/v1', model: 'FunAudioLLM/SenseVoiceSmall' },
  { id: 'custom-asr', label: '自定义 ASR', base_url: '', model: 'whisper-1' },
]

const asrNames = computed(() => Object.keys(store.asrProviders))
const selectedAsrId = ref<string | null>(null)
const isNewAsr = ref(false)
const showAsrPresetDialog = ref(false)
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

function selectAsrProvider(name: string) {
  isNewAsr.value = false
  selectedAsrId.value = name
  const cfg = store.asrProviders[name]
  if (cfg) {
    asrName.value = name
    asrForm.value = { ...cfg }
  }
  showAsrKey.value = false
}

function startNewAsrPreset(p: (typeof asrPresets)[number]) {
  showAsrPresetDialog.value = false
  isNewAsr.value = true
  selectedAsrId.value = null
  asrName.value = p.id
  asrForm.value = {
    base_url: p.base_url,
    api_key: '',
    model: p.model,
    prompt: '',
  }
}

async function saveAsr() {
  const id = asrName.value.trim()
  if (!id) {
    store.notify('请输入名称', 'error')
    return
  }
  try {
    await api.upsertAsrProvider(id, asrForm.value)
    await store.refreshProviders()
    isNewAsr.value = false
    selectedAsrId.value = id
    if (!store.preferences.default_asr_provider) {
      await store.savePreferences({ default_asr_provider: id })
    }
    store.notify(`已保存 ${id}`, 'success')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '保存失败', 'error')
  }
}

async function removeAsr(name: string) {
  await api.deleteAsrProvider(name)
  await store.refreshProviders()
  store.notify(`已删除 ${name}`, 'info')
  if (asrNames.value.length > 0) selectAsrProvider(asrNames.value[0])
  else {
    selectedAsrId.value = null
    isNewAsr.value = false
  }
}

async function testAsr(name: string) {
  try {
    const res = await api.testAsrProvider(name)
    store.notify(res.detail, res.ok ? 'success' : 'error')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '测试失败', 'error')
  }
}

// =========================================================================
// Local ONNX Models (Grid Mode)
// =========================================================================

const modelFilter = ref('')
const modelCategory = ref<'all' | 'asr' | 'ocr' | 'diarize'>('all')
const filteredModels = computed(() => {
  const q = modelFilter.value.trim().toLowerCase()
  return store.models.filter((m) => {
    if (modelCategory.value !== 'all' && m.category !== modelCategory.value) return false
    if (!q) return true
    return (
      m.id.toLowerCase().includes(q) ||
      m.engine.toLowerCase().includes(q) ||
      m.category.toLowerCase().includes(q)
    )
  })
})

function formatLanguages(langSupport: unknown): string {
  if (!langSupport || typeof langSupport !== 'object') return ''
  const obj = langSupport as { kind?: string; languages?: string[] }
  if (obj.kind === 'multilingual') return '多语言'
  if (Array.isArray(obj.languages) && obj.languages.length > 0) {
    return obj.languages.slice(0, 6).join(', ') + (obj.languages.length > 6 ? '…' : '')
  }
  return ''
}

async function downloadModel(id: string) {
  try {
    await api.downloadModel(id)
    store.notify(`开始下载 ${id}`, 'info')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '下载失败', 'error')
  }
}

async function cancelDownload(id: string) {
  await api.cancelModelDownload(id)
  store.notify(`已取消 ${id}`, 'info')
}

async function deleteModel(id: string) {
  await api.deleteModel(id)
  await store.refreshModels()
  store.notify(`已删除 ${id}`, 'info')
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
  if (llmSourceIds.value.length > 0) {
    selectLlmSource(llmSourceIds.value[0])
  }
  if (asrNames.value.length > 0) {
    selectAsrProvider(asrNames.value[0])
  }
})

watch(llmSourceIds, (ids) => {
  if (!selectedSourceId.value && !isNewSource.value && ids.length > 0) {
    selectLlmSource(ids[0])
  }
})

watch(asrNames, (ids) => {
  if (!selectedAsrId.value && !isNewAsr.value && ids.length > 0) {
    selectAsrProvider(ids[0])
  }
})
</script>

<template>
  <div class="flex flex-1 flex-col overflow-hidden">
    <!-- Top Category Header -->
    <header class="flex items-center justify-between border-b border-border bg-card px-5 py-3">
      <h1 class="text-base font-semibold tracking-tight">模型</h1>
      <Tabs :model-value="activeTab" @update:model-value="activeTab = $event as 'llm' | 'asr' | 'local'">
        <TabsList>
          <TabsTrigger value="llm">
            <Server class="size-3.5" />
            <span>LLM ({{ Object.keys(store.llmProviders).length }})</span>
          </TabsTrigger>
          <TabsTrigger value="asr">
            <Cloud class="size-3.5" />
            <span>远程 ASR ({{ asrNames.length }})</span>
          </TabsTrigger>
          <TabsTrigger value="local">
            <Cpu class="size-3.5" />
            <span>本地模型 ({{ store.models.filter((m) => m.downloaded).length }}/{{ store.models.length }})</span>
          </TabsTrigger>
        </TabsList>
      </Tabs>
    </header>

    <!-- =================================================================== -->
    <!-- Tab 1: LLM Workbench (AstrBot Source Sidebar + Config + Models)     -->
    <!-- =================================================================== -->
    <div v-if="activeTab === 'llm'" class="flex min-h-0 flex-1 overflow-hidden">
      <!-- Left: Provider Sources Panel -->
      <aside class="flex w-64 shrink-0 flex-col border-r border-border bg-card">
        <div class="flex items-center justify-between border-b border-border px-3.5 py-2.5">
          <span class="text-xs font-semibold text-muted-foreground">提供商</span>
          <Button size="xs" @click="showPresetDialog = true">
            <Plus class="size-3.5" />
            <span>新增</span>
          </Button>
        </div>

        <div class="flex-1 space-y-1.5 overflow-y-auto p-2">
          <div
            v-if="llmSourceIds.length === 0 && !isNewSource"
            class="p-6 text-center text-xs text-muted-foreground"
          >
            点击「新增」添加提供商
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
              {{ mergedLlmSources[sid]?.base_url || '未配置 URL' }}
            </p>
          </Card>

          <Card
            v-if="isNewSource"
            class="border-foreground/40 bg-accent/60 p-3"
          >
            <div class="flex items-center justify-between gap-2">
              <span class="truncate text-sm font-medium">{{ sourceIdInput || '新建提供商' }}</span>
              <Badge variant="outline" class="px-1.5 py-0 text-[10px]">新建</Badge>
            </div>
          </Card>
        </div>
      </aside>

      <!-- Right: Source Connection Config + Provider Models Panel -->
      <div
        v-if="selectedSourceId || isNewSource"
        class="flex min-w-0 flex-1 flex-col overflow-y-auto p-5"
      >
        <div class="mx-auto flex w-full max-w-4xl flex-col gap-5">
          <!-- Upper Section: Provider Source Connection Config -->
          <Card class="p-5">
            <div class="mb-4 flex flex-wrap items-center justify-between gap-2">
              <div class="flex items-center gap-2">
                <h2 class="text-sm font-semibold">
                  {{ isNewSource ? '新增提供商' : selectedSourceId }}
                </h2>
                <Badge variant="secondary" class="text-[10px] uppercase">
                  {{ sourceForm.api_style }}
                </Badge>
              </div>
              <div class="flex items-center gap-2">
                <Button
                  variant="outline"
                  size="xs"
                  :loading="savingSource"
                  @click="saveSource(false)"
                >
                  保存
                </Button>
                <Button
                  size="xs"
                  :loading="savingSource || fetchingModels"
                  @click="saveSource(true)"
                >
                  <RefreshCw v-if="!fetchingModels" class="size-3.5" />
                  <span>保存并获取模型</span>
                </Button>
                <Button
                  variant="ghost"
                  size="icon-xs"
                  title="删除提供商"
                  @click="deleteCurrentSource"
                >
                  <Trash2 class="size-3.5 text-destructive" />
                </Button>
              </div>
            </div>

            <div class="grid gap-3.5 sm:grid-cols-2">
              <div class="space-y-1.5">
                <Label>提供商 ID</Label>
                <Input
                  v-model="sourceIdInput"
                  :disabled="!isNewSource"
                  placeholder="openai / claude / deepseek"
                />
              </div>

              <div class="space-y-1.5">
                <Label>接口协议</Label>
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
                <Label>API Base URL</Label>
                <Input v-model="sourceForm.base_url" placeholder="https://api.openai.com/v1" />
              </div>

              <div class="space-y-1.5">
                <Label>API Key</Label>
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
                <Label>Temperature（可选）</Label>
                <Input v-model="sourceTempStr" type="number" step="0.1" placeholder="0.3" />
              </div>
            </div>
          </Card>

          <!-- Lower Section: ProviderModelsPanel (Configured Models + Available Models) -->
          <Card class="overflow-hidden">
            <!-- Configured Models -->
            <div class="p-5">
              <div class="mb-3 flex flex-wrap items-center justify-between gap-2">
                <div class="flex items-center gap-2">
                  <h3 class="text-sm font-semibold">已添加模型</h3>
                  <Badge variant="secondary" class="text-[10px]">
                    {{ configuredModelsForSource.length }}
                  </Badge>
                </div>

                <!-- Quick manual model input -->
                <div class="flex items-center gap-1.5">
                  <Input
                    v-model="manualModelId"
                    placeholder="手动输入模型 ID..."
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
                    <span>添加</span>
                  </Button>
                </div>
              </div>

              <div
                v-if="configuredModelsForSource.length === 0"
                class="rounded-md border border-dashed border-border p-5 text-center text-xs text-muted-foreground"
              >
                暂无模型，点击「保存并获取模型」从下方选择，或手动输入添加
              </div>

              <div v-else class="divide-y divide-border rounded-md border border-border">
                <div
                  v-for="item in configuredModelsForSource"
                  :key="item.id"
                  class="flex flex-wrap items-center justify-between gap-2 px-3 py-2 text-xs"
                >
                  <div class="flex min-w-0 items-center gap-2">
                    <span class="truncate font-mono font-medium">{{ item.config.model }}</span>
                    <Badge
                      v-if="store.preferences.default_llm_provider === item.id"
                      variant="default"
                      class="px-1.5 py-0 text-[10px]"
                    >
                      默认
                    </Badge>
                    <Badge
                      v-if="testResults[item.id]"
                      :variant="testResults[item.id].ok ? 'success' : 'destructive'"
                      class="max-w-48 truncate px-1.5 py-0 text-[10px]"
                    >
                      {{ testResults[item.id].detail }}
                    </Badge>
                  </div>

                  <div class="flex items-center gap-1">
                    <Button
                      v-if="store.preferences.default_llm_provider !== item.id"
                      variant="ghost"
                      size="xs"
                      class="h-7 px-2 text-[11px]"
                      @click="store.savePreferences({ default_llm_provider: item.id })"
                    >
                      <Star class="size-3" />
                      <span>设为默认</span>
                    </Button>
                    <Button
                      variant="outline"
                      size="xs"
                      class="h-7 px-2 text-[11px]"
                      :loading="testingInstanceId === item.id"
                      @click="testInstance(item.id)"
                    >
                      <Zap v-if="testingInstanceId !== item.id" class="size-3" />
                      <span>测试</span>
                    </Button>
                    <Button
                      variant="ghost"
                      size="icon-xs"
                      title="移除模型"
                      @click="removeModelInstance(item.id)"
                    >
                      <Minus class="size-3.5 text-destructive" />
                    </Button>
                  </div>
                </div>
              </div>
            </div>

            <Separator />

            <!-- Available Models Fetched From Source -->
            <div class="bg-muted/20 p-5">
              <div class="mb-3 flex flex-wrap items-center justify-between gap-2">
                <div class="flex items-center gap-2">
                  <h3 class="text-sm font-semibold">可用模型</h3>
                  <Badge v-if="availableModels.length > 0" variant="outline" class="text-[10px]">
                    {{ filteredAvailableModels.length }}/{{ availableModels.length }}
                  </Badge>
                </div>

                <div class="flex items-center gap-2">
                  <div class="relative flex items-center">
                    <Search class="pointer-events-none absolute left-2.5 size-3.5 text-muted-foreground" />
                    <Input
                      v-model="availableSearch"
                      placeholder="筛选模型..."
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
                    <span>获取模型</span>
                  </Button>
                </div>
              </div>

              <div
                v-if="availableModels.length === 0"
                class="rounded-md border border-dashed border-border p-5 text-center text-xs text-muted-foreground"
              >
                点击「获取模型」拉取该提供商支持的模型列表
              </div>

              <div
                v-else
                class="grid max-h-72 gap-1.5 overflow-y-auto pr-1 sm:grid-cols-2"
              >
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
                    :title="configuredModelNameSet.has(m) ? '移除' : '添加'"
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

      <!-- Empty Right Pane -->
      <div v-else class="flex flex-1 flex-col items-center justify-center gap-3 text-muted-foreground">
        <Server class="size-10 opacity-35" />
        <Button size="sm" @click="showPresetDialog = true">
          <Plus class="size-4" />
          <span>新增提供商</span>
        </Button>
      </div>
    </div>

    <!-- =================================================================== -->
    <!-- Tab 2: Remote ASR Workbench                                         -->
    <!-- =================================================================== -->
    <div v-else-if="activeTab === 'asr'" class="flex min-h-0 flex-1 overflow-hidden">
      <aside class="flex w-64 shrink-0 flex-col border-r border-border bg-card">
        <div class="flex items-center justify-between border-b border-border px-3.5 py-2.5">
          <span class="text-xs font-semibold text-muted-foreground">远程 ASR</span>
          <Button size="xs" @click="showAsrPresetDialog = true">
            <Plus class="size-3.5" />
            <span>新增</span>
          </Button>
        </div>

        <div class="flex-1 space-y-1.5 overflow-y-auto p-2">
          <div
            v-if="asrNames.length === 0 && !isNewAsr"
            class="p-6 text-center text-xs text-muted-foreground"
          >
            暂无配置
          </div>

          <Card
            v-for="name in asrNames"
            :key="name"
            class="cursor-pointer p-3 transition"
            :class="
              !isNewAsr && selectedAsrId === name
                ? 'border-foreground/40 bg-accent/60'
                : 'hover:border-foreground/20'
            "
            @click="selectAsrProvider(name)"
          >
            <div class="flex items-center justify-between gap-2">
              <span class="truncate text-sm font-medium">{{ name }}</span>
              <Badge
                v-if="store.preferences.default_asr_provider === name"
                variant="default"
                class="px-1.5 py-0 text-[10px]"
              >
                默认
              </Badge>
            </div>
            <p class="mt-1 truncate font-mono text-[11px] text-muted-foreground">
              {{ store.asrProviders[name]?.model }}
            </p>
          </Card>

          <Card v-if="isNewAsr" class="border-foreground/40 bg-accent/60 p-3">
            <div class="flex items-center justify-between gap-2">
              <span class="truncate text-sm font-medium">{{ asrName || '新建 ASR' }}</span>
              <Badge variant="outline" class="px-1.5 py-0 text-[10px]">新建</Badge>
            </div>
          </Card>
        </div>
      </aside>

      <div
        v-if="selectedAsrId || isNewAsr"
        class="flex min-w-0 flex-1 flex-col overflow-y-auto p-5"
      >
        <Card class="mx-auto w-full max-w-3xl p-5">
          <div class="mb-4 flex flex-wrap items-center justify-between gap-2">
            <h2 class="text-sm font-semibold">{{ isNewAsr ? '新增远程 ASR' : selectedAsrId }}</h2>
            <div class="flex items-center gap-2">
              <Button
                v-if="selectedAsrId && store.preferences.default_asr_provider !== selectedAsrId"
                variant="outline"
                size="xs"
                @click="store.savePreferences({ default_asr_provider: selectedAsrId })"
              >
                <Star class="size-3.5" />
                <span>设为默认</span>
              </Button>
              <Button
                v-if="selectedAsrId"
                variant="outline"
                size="xs"
                @click="testAsr(selectedAsrId)"
              >
                <Zap class="size-3.5" />
                <span>测试</span>
              </Button>
              <Button size="xs" @click="saveAsr">保存</Button>
              <Button
                v-if="selectedAsrId"
                variant="ghost"
                size="icon-xs"
                @click="removeAsr(selectedAsrId)"
              >
                <Trash2 class="size-3.5 text-destructive" />
              </Button>
            </div>
          </div>

          <div class="grid gap-3.5 sm:grid-cols-2">
            <div class="space-y-1.5">
              <Label>名称</Label>
              <Input v-model="asrName" :disabled="!isNewAsr" placeholder="openai-whisper" />
            </div>
            <div class="space-y-1.5">
              <Label>模型 ID</Label>
              <Input v-model="asrForm.model" placeholder="whisper-1" />
            </div>
            <div class="space-y-1.5 sm:col-span-2">
              <Label>API Base URL</Label>
              <Input v-model="asrForm.base_url" placeholder="https://api.openai.com/v1" />
            </div>
            <div class="space-y-1.5">
              <Label>API Key</Label>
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
              <Label>提示词（可选）</Label>
              <Input v-model="asrPromptStr" />
            </div>
          </div>
        </Card>
      </div>

      <div v-else class="flex flex-1 flex-col items-center justify-center gap-3 text-muted-foreground">
        <Cloud class="size-10 opacity-35" />
        <Button size="sm" @click="showAsrPresetDialog = true">
          <Plus class="size-4" />
          <span>新增远程 ASR</span>
        </Button>
      </div>
    </div>

    <!-- =================================================================== -->
    <!-- Tab 3: Local ONNX Models (AstrBot Grid Mode)                        -->
    <!-- =================================================================== -->
    <div v-else class="flex-1 overflow-y-auto p-6">
      <div class="mx-auto max-w-5xl space-y-4">
        <div class="flex flex-wrap items-center justify-between gap-3">
          <Tabs
            :model-value="modelCategory"
            @update:model-value="modelCategory = $event as 'all' | 'asr' | 'ocr' | 'diarize'"
          >
            <TabsList>
              <TabsTrigger value="all">全部 ({{ store.models.length }})</TabsTrigger>
              <TabsTrigger value="asr">
                语音 ({{ store.models.filter((m) => m.category === 'asr').length }})
              </TabsTrigger>
              <TabsTrigger value="ocr">
                OCR ({{ store.models.filter((m) => m.category === 'ocr').length }})
              </TabsTrigger>
              <TabsTrigger value="diarize">
                说话人 ({{ store.models.filter((m) => m.category === 'diarize').length }})
              </TabsTrigger>
            </TabsList>
          </Tabs>

          <div class="relative flex items-center">
            <Search class="pointer-events-none absolute left-2.5 size-3.5 text-muted-foreground" />
            <Input
              v-model="modelFilter"
              placeholder="搜索模型..."
              class="h-8 w-60 pl-8 text-xs"
            />
          </div>
        </div>

        <div class="grid gap-3 md:grid-cols-2 lg:grid-cols-3">
          <Card v-for="m in filteredModels" :key="m.id" class="flex flex-col justify-between p-4">
            <div>
              <div class="flex items-center justify-between gap-2">
                <div class="flex flex-wrap items-center gap-1.5">
                  <span class="text-sm font-semibold">{{ m.id }}</span>
                  <Badge variant="secondary" class="text-[10px] uppercase">{{ m.engine }}</Badge>
                  <Badge v-if="m.category === 'ocr' && m.role" variant="outline" class="text-[10px]">
                    {{ m.role === 'det' ? '检测' : '识别' }}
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
                    <X class="size-3" /> 取消
                  </Button>
                </div>
                <Progress :model-value="store.modelDownloads[m.id].progress" />
              </div>

              <div v-else class="flex items-center gap-2">
                <Button v-if="!m.downloaded" size="xs" @click="downloadModel(m.id)">
                  <Download class="size-3.5" />
                  <span>下载</span>
                </Button>
                <Button v-else variant="outline" size="xs" class="text-destructive" @click="deleteModel(m.id)">
                  <Trash2 class="size-3.5" />
                  <span>删除</span>
                </Button>
              </div>
            </div>
          </Card>
        </div>
      </div>
    </div>

    <!-- LLM Preset Picker Dialog -->
    <Dialog v-model:open="showPresetDialog" title="选择提供商模板">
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

    <!-- ASR Preset Picker Dialog -->
    <Dialog v-model:open="showAsrPresetDialog" title="选择远程 ASR 模板">
      <div class="grid gap-2 sm:grid-cols-2">
        <Card
          v-for="p in asrPresets"
          :key="p.id"
          class="cursor-pointer p-3 transition hover:border-foreground/40 hover:bg-accent/40"
          @click="startNewAsrPreset(p)"
        >
          <div class="text-sm font-medium">{{ p.label }}</div>
          <div class="mt-0.5 font-mono text-[11px] text-muted-foreground">{{ p.model }}</div>
        </Card>
      </div>
    </Dialog>
  </div>
</template>
