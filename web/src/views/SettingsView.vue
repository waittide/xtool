<script setup lang="ts">
import { CheckCircle2, Cloud, Cpu, Download, Plus, RefreshCw, Trash2, X } from 'lucide-vue-next'
import { computed, ref } from 'vue'
import { api } from '@/lib/api'
import { useSystemStore } from '@/stores/system'
import type { ApiStyle, AsrProviderConfig, LlmConfig } from '@/types/api'

const store = useSystemStore()
const activeTab = ref<'llm' | 'asr' | 'models'>('llm')

// ---- LLM Provider form ----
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
const fetchedLlmModels = ref<string[]>([])
const loadingModels = ref(false)

function editLlm(name: string, cfg: LlmConfig) {
  llmName.value = name
  llmForm.value = { ...cfg }
  fetchedLlmModels.value = []
}

async function saveLlm() {
  if (!llmName.value.trim()) {
    store.notify('请输入 Provider 名称', 'error')
    return
  }
  try {
    await api.upsertLlmProvider(llmName.value.trim(), llmForm.value)
    await store.refreshProviders()
    if (!store.preferences.default_llm_provider) {
      await store.savePreferences({ default_llm_provider: llmName.value.trim() })
    }
    store.notify(`已保存 LLM Provider: ${llmName.value}`, 'success')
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
    store.notify(`拉取到 ${res.models.length} 个模型`, 'success')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '拉取模型失败', 'error')
  } finally {
    loadingModels.value = false
  }
}

// ---- Cloud ASR Provider form ----
const asrName = ref('')
const asrForm = ref<AsrProviderConfig>({
  base_url: 'https://api.openai.com/v1',
  api_key: '',
  model: 'whisper-1',
  prompt: '',
})

function editAsr(name: string, cfg: AsrProviderConfig) {
  asrName.value = name
  asrForm.value = { ...cfg }
}

async function saveAsr() {
  if (!asrName.value.trim()) {
    store.notify('请输入云端 ASR Provider 名称', 'error')
    return
  }
  try {
    await api.upsertAsrProvider(asrName.value.trim(), asrForm.value)
    await store.refreshProviders()
    if (!store.preferences.default_asr_provider) {
      await store.savePreferences({ default_asr_provider: asrName.value.trim() })
    }
    store.notify(`已保存 ASR Provider: ${asrName.value}`, 'success')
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

// ---- Local Models ----
const modelFilter = ref('')
const filteredModels = computed(() => {
  const q = modelFilter.value.trim().toLowerCase()
  if (!q) return store.models
  return store.models.filter(
    (m) => m.id.toLowerCase().includes(q) || m.engine.toLowerCase().includes(q),
  )
})

async function downloadModel(id: string) {
  try {
    await api.downloadModel(id)
    store.notify(`开始下载模型 ${id}`, 'info')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '下载启动失败', 'error')
  }
}

async function cancelDownload(id: string) {
  await api.cancelModelDownload(id)
  store.notify(`已取消下载 ${id}`, 'info')
}

async function deleteModel(id: string) {
  await api.deleteModel(id)
  await store.refreshModels()
  store.notify(`已清理缓存模型 ${id}`, 'info')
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
  { value: 'completion', label: 'OpenAI Chat Completions (/chat/completions)' },
  { value: 'response', label: 'OpenAI Responses (/responses)' },
  { value: 'message', label: 'Anthropic Messages (/messages)' },
]
</script>

<template>
  <div class="flex flex-1 flex-col overflow-hidden">
    <header class="flex items-center justify-between border-b border-slate-200 bg-white px-6 py-4 dark:border-slate-800 dark:bg-slate-900">
      <div>
        <h1 class="text-lg font-semibold">模型与服务配置</h1>
        <p class="text-xs text-slate-500">所有配置持久化于服务端 config.toml，桌面重启或更换端口后自动保留</p>
      </div>
      <div class="flex rounded-lg bg-slate-100 p-1 text-xs font-medium dark:bg-slate-800">
        <button
          type="button"
          class="rounded-md px-3 py-1.5 transition"
          :class="activeTab === 'llm' ? 'bg-white text-indigo-600 shadow-xs dark:bg-slate-700 dark:text-indigo-300' : 'text-slate-600 dark:text-slate-400'"
          @click="activeTab = 'llm'"
        >
          LLM 翻译服务
        </button>
        <button
          type="button"
          class="rounded-md px-3 py-1.5 transition"
          :class="activeTab === 'asr' ? 'bg-white text-indigo-600 shadow-xs dark:bg-slate-700 dark:text-indigo-300' : 'text-slate-600 dark:text-slate-400'"
          @click="activeTab = 'asr'"
        >
          云端 ASR 服务
        </button>
        <button
          type="button"
          class="rounded-md px-3 py-1.5 transition"
          :class="activeTab === 'models' ? 'bg-white text-indigo-600 shadow-xs dark:bg-slate-700 dark:text-indigo-300' : 'text-slate-600 dark:text-slate-400'"
          @click="activeTab = 'models'"
        >
          本地离线模型 ({{ store.models.filter((m) => m.downloaded).length }}/{{ store.models.length }})
        </button>
      </div>
    </header>

    <div class="flex-1 overflow-y-auto p-6">
      <div class="mx-auto max-w-5xl">
        <!-- LLM Providers -->
        <div v-if="activeTab === 'llm'" class="grid gap-6 lg:grid-cols-5">
          <div class="space-y-3 lg:col-span-2">
            <h2 class="text-sm font-semibold text-slate-700 dark:text-slate-300">已配置 Provider</h2>
            <div v-if="Object.keys(store.llmProviders).length === 0" class="rounded-xl border border-dashed border-slate-300 p-6 text-center text-xs text-slate-400 dark:border-slate-700">
              尚未配置 LLM Provider，请在右侧添加
            </div>
            <div
              v-for="(cfg, name) in store.llmProviders"
              :key="name"
              class="rounded-xl border border-slate-200 bg-white p-4 shadow-xs dark:border-slate-800 dark:bg-slate-900"
            >
              <div class="flex items-start justify-between gap-2">
                <div class="min-w-0">
                  <div class="flex items-center gap-2">
                    <span class="font-semibold">{{ name }}</span>
                    <span class="rounded bg-slate-100 px-1.5 py-0.5 text-[10px] uppercase text-slate-600 dark:bg-slate-800 dark:text-slate-300">
                      {{ cfg.api_style }}
                    </span>
                  </div>
                  <p class="mt-1 truncate text-xs text-slate-500">{{ cfg.model }}</p>
                  <p class="truncate text-[11px] text-slate-400">{{ cfg.base_url }}</p>
                </div>
                <div class="flex items-center gap-1">
                  <button
                    type="button"
                    class="rounded-md px-2 py-1 text-xs text-indigo-600 hover:bg-indigo-50 dark:text-indigo-400 dark:hover:bg-indigo-950"
                    @click="editLlm(String(name), cfg)"
                  >
                    编辑
                  </button>
                  <button
                    type="button"
                    class="rounded-md p-1 text-slate-400 hover:bg-rose-50 hover:text-rose-600 dark:hover:bg-rose-950"
                    @click="removeLlm(String(name))"
                  >
                    <Trash2 class="h-3.5 w-3.5" />
                  </button>
                </div>
              </div>
              <div class="mt-3 flex items-center gap-2">
                <button
                  type="button"
                  :disabled="loadingModels"
                  class="inline-flex items-center gap-1 rounded-md border border-slate-200 px-2 py-1 text-[11px] hover:bg-slate-50 dark:border-slate-700 dark:hover:bg-slate-800"
                  @click="fetchModelsFor(String(name))"
                >
                  <RefreshCw class="h-3 w-3" :class="{ 'animate-spin': loadingModels }" />
                  <span>拉取模型</span>
                </button>
              </div>
            </div>
          </div>

          <div class="rounded-2xl border border-slate-200 bg-white p-5 shadow-xs lg:col-span-3 dark:border-slate-800 dark:bg-slate-900">
            <h2 class="mb-4 flex items-center gap-2 text-sm font-semibold">
              <Plus class="h-4 w-4 text-indigo-500" />
              <span>新增 / 编辑 LLM Provider</span>
            </h2>
            <form class="space-y-3.5" @submit.prevent="saveLlm">
              <div class="grid gap-3 sm:grid-cols-2">
                <label class="block text-xs">
                  <span class="mb-1 block font-medium text-slate-600 dark:text-slate-300">名称（唯一标识）</span>
                  <input v-model="llmName" placeholder="例如 openai / claude / deepseek" class="w-full rounded-lg border border-slate-300 bg-slate-50 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
                </label>
                <label class="block text-xs">
                  <span class="mb-1 block font-medium text-slate-600 dark:text-slate-300">API 协议风格</span>
                  <select v-model="llmForm.api_style" class="w-full rounded-lg border border-slate-300 bg-slate-50 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800">
                    <option v-for="s in apiStyles" :key="s.value" :value="s.value">{{ s.label }}</option>
                  </select>
                </label>
              </div>

              <label class="block text-xs">
                <span class="mb-1 block font-medium text-slate-600 dark:text-slate-300">Base URL</span>
                <input v-model="llmForm.base_url" placeholder="https://api.openai.com/v1" class="w-full rounded-lg border border-slate-300 bg-slate-50 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
              </label>

              <label class="block text-xs">
                <span class="mb-1 block font-medium text-slate-600 dark:text-slate-300">API Key</span>
                <input v-model="llmForm.api_key" type="password" placeholder="sk-..." class="w-full rounded-lg border border-slate-300 bg-slate-50 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
              </label>

              <div class="grid gap-3 sm:grid-cols-2">
                <label class="block text-xs">
                  <span class="mb-1 block font-medium text-slate-600 dark:text-slate-300">模型 ID</span>
                  <input v-model="llmForm.model" placeholder="gpt-4o-mini / claude-sonnet-4-5" class="w-full rounded-lg border border-slate-300 bg-slate-50 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
                </label>
                <label class="block text-xs">
                  <span class="mb-1 block font-medium text-slate-600 dark:text-slate-300">Temperature（可选）</span>
                  <input v-model.number="llmForm.temperature" type="number" step="0.1" min="0" max="2" class="w-full rounded-lg border border-slate-300 bg-slate-50 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
                </label>
              </div>

              <div v-if="fetchedLlmModels.length > 0" class="rounded-lg bg-slate-50 p-3 dark:bg-slate-800/60">
                <p class="mb-2 text-[11px] font-medium text-slate-500">点击填入可用模型：</p>
                <div class="flex max-h-28 flex-wrap gap-1.5 overflow-y-auto">
                  <button
                    v-for="m in fetchedLlmModels"
                    :key="m"
                    type="button"
                    class="rounded border border-slate-200 bg-white px-2 py-0.5 text-[11px] hover:border-indigo-400 dark:border-slate-700 dark:bg-slate-900"
                    @click="llmForm.model = m"
                  >
                    {{ m }}
                  </button>
                </div>
              </div>

              <button type="submit" class="rounded-lg bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-500">
                保存 Provider
              </button>
            </form>
          </div>
        </div>

        <!-- Cloud ASR Providers -->
        <div v-else-if="activeTab === 'asr'" class="grid gap-6 lg:grid-cols-5">
          <div class="space-y-3 lg:col-span-2">
            <h2 class="text-sm font-semibold text-slate-700 dark:text-slate-300">已配置云端 ASR</h2>
            <div v-if="Object.keys(store.asrProviders).length === 0" class="rounded-xl border border-dashed border-slate-300 p-6 text-center text-xs text-slate-400 dark:border-slate-700">
              尚未配置云端 ASR（兼容 OpenAI Whisper / Groq / SiliconFlow 等 /audio/transcriptions 接口）
            </div>
            <div
              v-for="(cfg, name) in store.asrProviders"
              :key="name"
              class="rounded-xl border border-slate-200 bg-white p-4 shadow-xs dark:border-slate-800 dark:bg-slate-900"
            >
              <div class="flex items-start justify-between">
                <div class="min-w-0">
                  <div class="flex items-center gap-2">
                    <Cloud class="h-4 w-4 text-emerald-500" />
                    <span class="font-semibold">{{ name }}</span>
                  </div>
                  <p class="mt-1 truncate text-xs text-slate-500">{{ cfg.model }}</p>
                  <p class="truncate text-[11px] text-slate-400">{{ cfg.base_url }}</p>
                </div>
                <div class="flex items-center gap-1">
                  <button
                    type="button"
                    class="rounded-md px-2 py-1 text-xs text-indigo-600 hover:bg-indigo-50 dark:text-indigo-400"
                    @click="editAsr(String(name), cfg)"
                  >
                    编辑
                  </button>
                  <button
                    type="button"
                    class="rounded-md p-1 text-slate-400 hover:text-rose-600"
                    @click="removeAsr(String(name))"
                  >
                    <Trash2 class="h-3.5 w-3.5" />
                  </button>
                </div>
              </div>
              <button
                type="button"
                class="mt-3 rounded-md border border-slate-200 px-2.5 py-1 text-[11px] hover:bg-slate-50 dark:border-slate-700 dark:hover:bg-slate-800"
                @click="testAsr(String(name))"
              >
                测试连通性
              </button>
            </div>
          </div>

          <div class="rounded-2xl border border-slate-200 bg-white p-5 shadow-xs lg:col-span-3 dark:border-slate-800 dark:bg-slate-900">
            <h2 class="mb-4 text-sm font-semibold">新增 / 编辑云端 ASR Provider</h2>
            <form class="space-y-3.5" @submit.prevent="saveAsr">
              <label class="block text-xs">
                <span class="mb-1 block font-medium text-slate-600 dark:text-slate-300">名称</span>
                <input v-model="asrName" placeholder="例如 openai-whisper / groq-whisper" class="w-full rounded-lg border border-slate-300 bg-slate-50 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
              </label>
              <label class="block text-xs">
                <span class="mb-1 block font-medium text-slate-600 dark:text-slate-300">Base URL</span>
                <input v-model="asrForm.base_url" placeholder="https://api.openai.com/v1" class="w-full rounded-lg border border-slate-300 bg-slate-50 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
              </label>
              <label class="block text-xs">
                <span class="mb-1 block font-medium text-slate-600 dark:text-slate-300">API Key</span>
                <input v-model="asrForm.api_key" type="password" placeholder="sk-..." class="w-full rounded-lg border border-slate-300 bg-slate-50 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
              </label>
              <label class="block text-xs">
                <span class="mb-1 block font-medium text-slate-600 dark:text-slate-300">模型 ID</span>
                <input v-model="asrForm.model" placeholder="whisper-1 / whisper-large-v3-turbo" class="w-full rounded-lg border border-slate-300 bg-slate-50 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
              </label>
              <label class="block text-xs">
                <span class="mb-1 block font-medium text-slate-600 dark:text-slate-300">默认提示词（可选）</span>
                <input v-model="asrForm.prompt" placeholder="专有名词、标点风格提示" class="w-full rounded-lg border border-slate-300 bg-slate-50 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
              </label>
              <button type="submit" class="rounded-lg bg-emerald-600 px-4 py-2 text-sm font-medium text-white hover:bg-emerald-500">
                保存 ASR Provider
              </button>
            </form>
          </div>
        </div>

        <!-- Local ASR & Diarize Models -->
        <div v-else class="space-y-4">
          <div class="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900">
            <div class="flex items-center gap-2.5 text-sm">
              <Cpu class="h-5 w-5 text-indigo-500" />
              <div>
                <p class="font-medium">本地模型目录（来自统一 models.json 清单）</p>
                <p class="text-xs text-slate-500">
                  <template v-if="store.localAsrEnabled">
                    当前二进制已开启本地离线推理（Whisper / ONNX 多引擎 / 说话人分离）
                  </template>
                  <template v-else>
                    当前为轻量服务端编译，可提前缓存模型；启用本地推理需使用 <code>--features local-asr</code> 编译（需 cmake）
                  </template>
                </p>
              </div>
            </div>
            <input
              v-model="modelFilter"
              placeholder="搜索模型名或引擎 (whisper / parakeet / sensevoice...)"
              class="w-72 rounded-lg border border-slate-300 bg-slate-50 px-3 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-800"
            />
          </div>

          <div class="grid gap-3 md:grid-cols-2">
            <div
              v-for="m in filteredModels"
              :key="m.id"
              class="flex flex-col justify-between rounded-xl border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900"
            >
              <div>
                <div class="flex items-center justify-between gap-2">
                  <div class="flex items-center gap-2">
                    <span class="font-semibold">{{ m.id }}</span>
                    <span class="rounded bg-indigo-50 px-1.5 py-0.5 text-[10px] font-medium uppercase text-indigo-600 dark:bg-indigo-950 dark:text-indigo-300">
                      {{ m.engine }}
                    </span>
                  </div>
                  <span v-if="m.downloaded" class="inline-flex items-center gap-1 text-xs font-medium text-emerald-600 dark:text-emerald-400">
                    <CheckCircle2 class="h-3.5 w-3.5" />
                    已缓存 ({{ formatBytes(m.disk_bytes) }})
                  </span>
                </div>
                <div class="mt-2 flex flex-wrap gap-3 text-[11px] text-slate-500">
                  <span v-if="m.size_label">大小: {{ m.size_label }}</span>
                  <span v-if="m.ram_mb">内存需求: {{ m.ram_mb }} MB</span>
                  <span v-if="m.accuracy">准确度: {{ m.accuracy }}/5</span>
                  <span v-if="m.speed">速度: {{ m.speed }}/5</span>
                </div>
              </div>

              <div class="mt-3">
                <div v-if="store.modelDownloads[m.id]?.status === 'downloading'" class="space-y-1.5">
                  <div class="flex items-center justify-between text-xs">
                    <span class="text-indigo-600">下载中 {{ store.modelDownloads[m.id].progress }}%</span>
                    <button type="button" class="inline-flex items-center gap-1 text-rose-500 hover:underline" @click="cancelDownload(m.id)">
                      <X class="h-3 w-3" /> 取消
                    </button>
                  </div>
                  <div class="h-1.5 overflow-hidden rounded-full bg-slate-200 dark:bg-slate-700">
                    <div
                      class="h-full bg-indigo-600 transition-all"
                      :style="{ width: `${store.modelDownloads[m.id].progress}%` }"
                    />
                  </div>
                </div>

                <div v-else class="flex items-center gap-2">
                  <button
                    v-if="!m.downloaded"
                    type="button"
                    class="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-indigo-500"
                    @click="downloadModel(m.id)"
                  >
                    <Download class="h-3.5 w-3.5" />
                    <span>下载模型</span>
                  </button>
                  <button
                    v-else
                    type="button"
                    class="inline-flex items-center gap-1.5 rounded-lg border border-rose-200 px-3 py-1.5 text-xs font-medium text-rose-600 hover:bg-rose-50 dark:border-rose-900 dark:hover:bg-rose-950"
                    @click="deleteModel(m.id)"
                  >
                    <Trash2 class="h-3.5 w-3.5" />
                    <span>删除缓存</span>
                  </button>
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
