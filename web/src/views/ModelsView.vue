<script setup lang="ts">
import { CheckCircle2, Cloud, Download, Plus, RefreshCw, Trash2, X } from 'lucide-vue-next'
import { computed, ref } from 'vue'
import {
  Badge,
  Button,
  Card,
  Input,
  Label,
  Progress,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
  Tabs,
  TabsList,
  TabsTrigger,
} from '@/components/ui'
import { api } from '@/lib/api'
import { useSystemStore } from '@/stores/system'
import type { ApiStyle, AsrProviderConfig, LlmConfig } from '@/types/api'

const store = useSystemStore()
const activeTab = ref<'llm' | 'asr' | 'local'>('llm')

// ---- LLM Provider ----
const llmName = ref('')
const llmForm = ref<LlmConfig>({
  api_style: 'completion',
  base_url: 'https://api.openai.com/v1',
  api_key: '',
  model: 'gpt-4o-mini',
  temperature: 0.3,
  top_p: null,
  top_k: null,
})
const llmTempStr = computed({
  get: () => (llmForm.value.temperature != null ? String(llmForm.value.temperature) : ''),
  set: (v: string) => {
    const n = Number(v)
    llmForm.value.temperature = v.trim() === '' || Number.isNaN(n) ? null : n
  },
})
const fetchedLlmModels = ref<string[]>([])
const loadingModels = ref(false)

function editLlm(name: string, cfg: LlmConfig) {
  llmName.value = name
  llmForm.value = { ...cfg }
  fetchedLlmModels.value = []
}

async function saveLlm() {
  if (!llmName.value.trim()) {
    store.notify('请输入名称', 'error')
    return
  }
  try {
    await api.upsertLlmProvider(llmName.value.trim(), llmForm.value)
    await store.refreshProviders()
    if (!store.preferences.default_llm_provider) {
      await store.savePreferences({ default_llm_provider: llmName.value.trim() })
    }
    store.notify(`已保存 ${llmName.value}`, 'success')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '保存失败', 'error')
  }
}

async function removeLlm(name: string) {
  await api.deleteLlmProvider(name)
  await store.refreshProviders()
  store.notify(`已删除 ${name}`, 'info')
}

async function fetchModelsFor(name: string) {
  loadingModels.value = true
  try {
    const res = await api.fetchLlmModels(name)
    fetchedLlmModels.value = res.models
    store.notify(`已拉取 ${res.models.length} 个模型`, 'success')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '拉取失败', 'error')
  } finally {
    loadingModels.value = false
  }
}

// ---- Remote ASR ----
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

function editAsr(name: string, cfg: AsrProviderConfig) {
  asrName.value = name
  asrForm.value = { ...cfg }
}

async function saveAsr() {
  if (!asrName.value.trim()) {
    store.notify('请输入名称', 'error')
    return
  }
  try {
    await api.upsertAsrProvider(asrName.value.trim(), asrForm.value)
    await store.refreshProviders()
    if (!store.preferences.default_asr_provider) {
      await store.savePreferences({ default_asr_provider: asrName.value.trim() })
    }
    store.notify(`已保存 ${asrName.value}`, 'success')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '保存失败', 'error')
  }
}

async function removeAsr(name: string) {
  await api.deleteAsrProvider(name)
  await store.refreshProviders()
  store.notify(`已删除 ${name}`, 'info')
}

async function testAsr(name: string) {
  try {
    const res = await api.testAsrProvider(name)
    store.notify(res.detail, res.ok ? 'success' : 'error')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '测试失败', 'error')
  }
}

// ---- Local ONNX Models ----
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

const apiStyles: Array<{ value: ApiStyle; label: string }> = [
  { value: 'completion', label: 'OpenAI Chat Completions' },
  { value: 'response', label: 'OpenAI Responses' },
  { value: 'message', label: 'Anthropic Messages' },
]
</script>

<template>
  <div class="flex flex-1 flex-col overflow-hidden">
    <header class="flex items-center justify-between border-b border-border bg-card px-6 py-3.5">
      <h1 class="text-base font-semibold tracking-tight">模型</h1>
      <Tabs :model-value="activeTab" @update:model-value="activeTab = $event as 'llm' | 'asr' | 'local'">
        <TabsList>
          <TabsTrigger value="llm">远程 LLM</TabsTrigger>
          <TabsTrigger value="asr">远程 ASR</TabsTrigger>
          <TabsTrigger value="local">
            本地模型 ({{ store.models.filter((m) => m.downloaded).length }}/{{ store.models.length }})
          </TabsTrigger>
        </TabsList>
      </Tabs>
    </header>

    <div class="flex-1 overflow-y-auto p-6">
      <div class="mx-auto max-w-5xl">
        <!-- Remote LLM -->
        <div v-if="activeTab === 'llm'" class="grid gap-6 lg:grid-cols-5">
          <div class="space-y-2.5 lg:col-span-2">
            <Card
              v-if="Object.keys(store.llmProviders).length === 0"
              class="border-dashed p-6 text-center text-xs text-muted-foreground"
            >
              暂无配置
            </Card>
            <Card v-for="(cfg, name) in store.llmProviders" :key="name" class="p-3.5">
              <div class="flex items-start justify-between gap-2">
                <div class="min-w-0">
                  <div class="flex items-center gap-2">
                    <span class="text-sm font-medium">{{ name }}</span>
                    <Badge variant="secondary" class="text-[10px] uppercase">{{ cfg.api_style }}</Badge>
                  </div>
                  <p class="mt-1 truncate text-xs text-muted-foreground">{{ cfg.model }}</p>
                </div>
                <div class="flex items-center gap-1">
                  <Button variant="ghost" size="xs" @click="editLlm(String(name), cfg)">编辑</Button>
                  <Button variant="ghost" size="icon-xs" @click="removeLlm(String(name))">
                    <Trash2 class="size-3.5 text-destructive" />
                  </Button>
                </div>
              </div>
              <div class="mt-2.5">
                <Button variant="outline" size="xs" :loading="loadingModels" @click="fetchModelsFor(String(name))">
                  <RefreshCw v-if="!loadingModels" class="size-3" />
                  <span>拉取模型</span>
                </Button>
              </div>
            </Card>
          </div>

          <Card class="p-5 lg:col-span-3">
            <h2 class="mb-4 flex items-center gap-1.5 text-sm font-semibold">
              <Plus class="size-4" />
              <span>添加 / 编辑 LLM</span>
            </h2>
            <form class="space-y-3.5" @submit.prevent="saveLlm">
              <div class="grid gap-3 sm:grid-cols-2">
                <div class="space-y-1.5">
                  <Label>名称</Label>
                  <Input v-model="llmName" placeholder="openai / claude" />
                </div>
                <div class="space-y-1.5">
                  <Label>协议</Label>
                  <Select
                    :model-value="llmForm.api_style"
                    @update:model-value="llmForm.api_style = $event as ApiStyle"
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
              </div>

              <div class="space-y-1.5">
                <Label>Base URL</Label>
                <Input v-model="llmForm.base_url" placeholder="https://api.openai.com/v1" />
              </div>

              <div class="space-y-1.5">
                <Label>API Key</Label>
                <Input v-model="llmForm.api_key" type="password" placeholder="sk-..." />
              </div>

              <div class="grid gap-3 sm:grid-cols-2">
                <div class="space-y-1.5">
                  <Label>模型</Label>
                  <Input v-model="llmForm.model" placeholder="gpt-4o-mini" />
                </div>
                <div class="space-y-1.5">
                  <Label>Temperature</Label>
                  <Input v-model="llmTempStr" type="number" step="0.1" min="0" max="2" />
                </div>
              </div>

              <div v-if="fetchedLlmModels.length > 0" class="flex max-h-28 flex-wrap gap-1.5 overflow-y-auto rounded-lg bg-muted p-2.5">
                <Button
                  v-for="m in fetchedLlmModels"
                  :key="m"
                  variant="outline"
                  size="xs"
                  class="h-6 px-2 text-[11px]"
                  @click="llmForm.model = m"
                >
                  {{ m }}
                </Button>
              </div>

              <Button type="submit" size="sm">保存</Button>
            </form>
          </Card>
        </div>

        <!-- Remote ASR -->
        <div v-else-if="activeTab === 'asr'" class="grid gap-6 lg:grid-cols-5">
          <div class="space-y-2.5 lg:col-span-2">
            <Card
              v-if="Object.keys(store.asrProviders).length === 0"
              class="border-dashed p-6 text-center text-xs text-muted-foreground"
            >
              暂无配置
            </Card>
            <Card v-for="(cfg, name) in store.asrProviders" :key="name" class="p-3.5">
              <div class="flex items-start justify-between gap-2">
                <div class="min-w-0">
                  <div class="flex items-center gap-1.5">
                    <Cloud class="size-3.5 text-muted-foreground" />
                    <span class="text-sm font-medium">{{ name }}</span>
                  </div>
                  <p class="mt-1 truncate text-xs text-muted-foreground">{{ cfg.model }}</p>
                </div>
                <div class="flex items-center gap-1">
                  <Button variant="ghost" size="xs" @click="editAsr(String(name), cfg)">编辑</Button>
                  <Button variant="ghost" size="icon-xs" @click="removeAsr(String(name))">
                    <Trash2 class="size-3.5 text-destructive" />
                  </Button>
                </div>
              </div>
              <div class="mt-2.5">
                <Button variant="outline" size="xs" @click="testAsr(String(name))">测试连接</Button>
              </div>
            </Card>
          </div>

          <Card class="p-5 lg:col-span-3">
            <h2 class="mb-4 flex items-center gap-1.5 text-sm font-semibold">
              <Plus class="size-4" />
              <span>添加 / 编辑远程 ASR</span>
            </h2>
            <form class="space-y-3.5" @submit.prevent="saveAsr">
              <div class="space-y-1.5">
                <Label>名称</Label>
                <Input v-model="asrName" placeholder="openai-whisper" />
              </div>
              <div class="space-y-1.5">
                <Label>Base URL</Label>
                <Input v-model="asrForm.base_url" placeholder="https://api.openai.com/v1" />
              </div>
              <div class="space-y-1.5">
                <Label>API Key</Label>
                <Input v-model="asrForm.api_key" type="password" placeholder="sk-..." />
              </div>
              <div class="space-y-1.5">
                <Label>模型</Label>
                <Input v-model="asrForm.model" placeholder="whisper-1" />
              </div>
              <div class="space-y-1.5">
                <Label>提示词（可选）</Label>
                <Input v-model="asrPromptStr" />
              </div>
              <Button type="submit" size="sm">保存</Button>
            </form>
          </Card>
        </div>

        <!-- Local Models -->
        <div v-else class="space-y-4">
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

            <Input
              v-model="modelFilter"
              placeholder="搜索模型..."
              class="h-8 w-60 text-xs"
            />
          </div>

          <div class="grid gap-3 md:grid-cols-2">
            <Card v-for="m in filteredModels" :key="m.id" class="flex flex-col justify-between p-4">
              <div>
                <div class="flex items-center justify-between gap-2">
                  <div class="flex flex-wrap items-center gap-1.5">
                    <span class="text-sm font-semibold">{{ m.id }}</span>
                    <Badge variant="secondary" class="text-[10px] uppercase">{{ m.engine }}</Badge>
                    <Badge v-if="m.category === 'ocr' && m.role" variant="outline" class="text-[10px] uppercase">
                      {{ m.role === 'det' ? '检测' : '识别' }}
                    </Badge>
                  </div>
                  <Badge v-if="m.downloaded" variant="success" class="gap-1">
                    <CheckCircle2 class="size-3" />
                    {{ formatBytes(m.disk_bytes) }}
                  </Badge>
                </div>
                <div class="mt-2 flex flex-wrap gap-3 text-[11px] text-muted-foreground">
                  <span v-if="m.size_label">{{ m.size_label }}</span>
                  <span v-if="m.ram_mb">RAM {{ m.ram_mb }}MB</span>
                  <span v-if="m.accuracy">准确 {{ m.accuracy }}/5</span>
                  <span v-if="m.speed">速度 {{ m.speed }}/5</span>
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
    </div>
  </div>
</template>
