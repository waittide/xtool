<script setup lang="ts">
import {
  Check,
  FileText,
  FolderOpen,
  Pause,
  Play,
  Plus,
  RotateCcw,
  Save,
  Search,
  Subtitles,
  Trash2,
  Upload,
} from 'lucide-vue-next'
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import SubtitleExportBar from '@/components/SubtitleExportBar.vue'
import { api, formatTimeMs, sseHub } from '@/lib/api'
import { isTauriDesktop, pickLocalFile, pickLocalFolder } from '@/lib/desktop'
import { useSystemStore } from '@/stores/system'
import type { TranslateItemView, TranslateProjectSummary } from '@/types/api'

const store = useSystemStore()
const route = useRoute()

const projects = ref<TranslateProjectSummary[]>([])
const selectedId = ref<string | null>(null)
const items = ref<TranslateItemView[]>([])
const totalItems = ref(0)
const statusFilter = ref<string>('all')
const fileFilter = ref<string>('')
const searchQuery = ref('')
const offset = ref(0)
const limit = 100

const editingKey = ref<string | null>(null)
const editingDraft = ref('')

// New project dialog
const showNewDialog = ref(false)
const newName = ref('')
const newSourceLang = ref('en')
const newTargetLang = ref('zh-Hans')
const newProvider = ref('')
const newTaskLimit = ref(4)
const newRetryLimit = ref(3)
const uploadFiles = ref<File[]>([])
const creating = ref(false)

const selectedProject = computed(
  () => projects.value.find((p) => p.id === selectedId.value) ?? null,
)

const progressPct = computed(() => {
  const p = selectedProject.value
  if (!p || p.counts.total === 0) return 0
  return Math.round(((p.counts.success + p.counts.failure) / p.counts.total) * 100)
})

const providerNames = computed(() => Object.keys(store.llmProviders))
const desktopCapable = computed(() => isTauriDesktop() && !!store.info?.capabilities.desktop_native_fs)

let unsubSse: (() => void) | null = null
let itemReloadTimer: number | null = null

async function loadProjects() {
  projects.value = await api.listTranslateProjects()
  const qId = typeof route.query.project === 'string' ? route.query.project : null
  if (qId && projects.value.some((p) => p.id === qId)) {
    selectedId.value = qId
  } else if (!selectedId.value && projects.value.length > 0) {
    selectedId.value = projects.value[0].id
  }
}

async function loadItems() {
  if (!selectedId.value) {
    items.value = []
    totalItems.value = 0
    return
  }
  const page = await api.queryTranslateItems(selectedId.value, {
    status: statusFilter.value === 'all' ? undefined : statusFilter.value,
    file: fileFilter.value || undefined,
    q: searchQuery.value.trim() || undefined,
    offset: offset.value,
    limit,
  })
  items.value = page.items
  totalItems.value = page.total
}

function scheduleReloadItems() {
  if (itemReloadTimer != null) return
  itemReloadTimer = window.setTimeout(() => {
    itemReloadTimer = null
    void loadItems()
  }, 450)
}

onMounted(async () => {
  newProvider.value = store.preferences.default_llm_provider || providerNames.value[0] || ''
  await loadProjects()
  await loadItems()

  unsubSse = sseHub.subscribe((ev) => {
    if (ev.topic !== 'translate') return
    if (ev.kind === 'progress' && ev.payload.summary) {
      const sum = ev.payload.summary as TranslateProjectSummary
      const idx = projects.value.findIndex((p) => p.id === sum.id)
      if (idx >= 0) {
        projects.value[idx] = sum
      } else {
        projects.value.unshift(sum)
      }
      if (sum.id === selectedId.value) {
        scheduleReloadItems()
      }
    } else if (ev.kind === 'error') {
      store.notify(String(ev.payload.message ?? '翻译任务异常'), 'error')
    }
  })
})

onUnmounted(() => {
  unsubSse?.()
  if (itemReloadTimer != null) window.clearTimeout(itemReloadTimer)
})

watch([selectedId, statusFilter, fileFilter, offset], () => {
  void loadItems()
})

function onSearchSubmit() {
  offset.value = 0
  void loadItems()
}

function onFileInputChange(e: Event) {
  const input = e.target as HTMLInputElement
  uploadFiles.value = input.files ? Array.from(input.files) : []
  if (!newName.value && uploadFiles.value.length === 1) {
    newName.value = uploadFiles.value[0].name.replace(/\.[^.]+$/, '')
  }
}

async function submitUploadProject() {
  if (uploadFiles.value.length === 0) {
    store.notify('请先选择要翻译的文件 (.txt / .srt / .vtt / .ass)', 'error')
    return
  }
  creating.value = true
  try {
    const form = new FormData()
    form.set('name', newName.value.trim())
    form.set('source_language', newSourceLang.value)
    form.set('target_language', newTargetLang.value)
    form.set('provider', newProvider.value)
    form.set('task_limit', String(newTaskLimit.value))
    form.set('retry_limit', String(newRetryLimit.value))
    for (const f of uploadFiles.value) {
      form.append('files', f, f.name)
    }
    const created = await api.uploadTranslateProject(form)
    projects.value.unshift(created)
    selectedId.value = created.id
    showNewDialog.value = false
    uploadFiles.value = []
    newName.value = ''
    store.notify(`已创建翻译工程: ${created.name}`, 'success')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '创建工程失败', 'error')
  } finally {
    creating.value = false
  }
}

async function importFromDesktop(folder: boolean) {
  const chosen = folder
    ? await pickLocalFolder()
    : await pickLocalFile(['txt', 'srt', 'vtt', 'ass', 'ssa', 'md'])
  if (!chosen) return
  creating.value = true
  try {
    const created = await api.importTranslateLocalPath({
      path: chosen,
      name: newName.value.trim() || undefined,
      source_language: newSourceLang.value,
      target_language: newTargetLang.value,
      config: {
        provider: newProvider.value,
        task_limit: newTaskLimit.value,
        retry_limit: newRetryLimit.value,
        task_timeout_ms: 120_000,
      },
    })
    projects.value.unshift(created)
    selectedId.value = created.id
    showNewDialog.value = false
    newName.value = ''
    store.notify(`已从本地导入工程: ${created.name}`, 'success')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '本地导入失败', 'error')
  } finally {
    creating.value = false
  }
}

async function startSelected() {
  if (!selectedProject.value) return
  try {
    const updated = await api.startTranslate(selectedProject.value.id)
    const idx = projects.value.findIndex((p) => p.id === updated.id)
    if (idx >= 0) projects.value[idx] = updated
    store.notify('翻译任务已启动', 'success')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '启动失败', 'error')
  }
}

async function pauseSelected() {
  if (!selectedProject.value) return
  await api.pauseTranslate(selectedProject.value.id)
  store.notify('正在暂停翻译...', 'info')
}

async function retryFailedSelected() {
  if (!selectedProject.value) return
  const res = await api.retryFailedTranslate(selectedProject.value.id)
  store.notify(`已将 ${res.requeued} 条失败项重新加入队列`, 'success')
  await loadItems()
}

async function changeProjectProvider(provider: string) {
  if (!selectedProject.value) return
  try {
    const updated = await api.updateTranslateConfig(selectedProject.value.id, {
      config: { ...selectedProject.value.config, provider },
    })
    const idx = projects.value.findIndex((p) => p.id === updated.id)
    if (idx >= 0) projects.value[idx] = updated
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '更新配置失败', 'error')
  }
}

async function removeProject(id: string) {
  await api.deleteTranslateProject(id)
  projects.value = projects.value.filter((p) => p.id !== id)
  if (selectedId.value === id) {
    selectedId.value = projects.value[0]?.id ?? null
  }
  store.notify('已删除翻译工程', 'info')
}

function startEdit(item: TranslateItemView) {
  editingKey.value = `${item.file}:${item.line}`
  editingDraft.value = item.target ?? ''
}

async function saveEdit(item: TranslateItemView) {
  if (!selectedId.value) return
  await api.updateTranslateItem(selectedId.value, item.file, item.line, editingDraft.value)
  item.target = editingDraft.value
  item.status = 'success'
  editingKey.value = null
  store.notify('译文已保存', 'success')
}

function statusBadgeClass(status: string): string {
  switch (status) {
    case 'success':
      return 'bg-emerald-50 text-emerald-700 dark:bg-emerald-950 dark:text-emerald-300'
    case 'failure':
      return 'bg-rose-50 text-rose-700 dark:bg-rose-950 dark:text-rose-300'
    case 'translating':
      return 'bg-indigo-50 text-indigo-700 dark:bg-indigo-950 dark:text-indigo-300'
    default:
      return 'bg-slate-100 text-slate-600 dark:bg-slate-800 dark:text-slate-400'
  }
}
</script>

<template>
  <div class="flex flex-1 overflow-hidden">
    <!-- Left Project Sidebar -->
    <aside class="flex w-72 shrink-0 flex-col border-r border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900">
      <div class="flex items-center justify-between border-b border-slate-200 px-4 py-3 dark:border-slate-800">
        <h2 class="text-sm font-semibold">翻译工程</h2>
        <button
          type="button"
          class="inline-flex items-center gap-1 rounded-lg bg-indigo-600 px-2.5 py-1.5 text-xs font-medium text-white hover:bg-indigo-500"
          @click="showNewDialog = true"
        >
          <Plus class="h-3.5 w-3.5" />
          <span>新建</span>
        </button>
      </div>

      <div class="flex-1 space-y-1.5 overflow-y-auto p-2.5">
        <div v-if="projects.length === 0" class="p-6 text-center text-xs text-slate-400">
          暂无翻译工程，点击右上角「新建」上传 TXT / SRT / VTT / ASS 文件
        </div>
        <div
          v-for="p in projects"
          :key="p.id"
          class="group cursor-pointer rounded-xl border p-3 transition"
          :class="
            p.id === selectedId
              ? 'border-indigo-400 bg-indigo-50/50 dark:border-indigo-700 dark:bg-indigo-950/30'
              : 'border-slate-200 bg-white hover:border-slate-300 dark:border-slate-800 dark:bg-slate-900'
          "
          @click="selectedId = p.id; offset = 0; fileFilter = ''"
        >
          <div class="flex items-start justify-between gap-2">
            <div class="flex min-w-0 items-center gap-1.5">
              <Subtitles v-if="p.kind === 'subtitle'" class="h-4 w-4 shrink-0 text-emerald-500" />
              <FileText v-else class="h-4 w-4 shrink-0 text-indigo-500" />
              <span class="truncate text-sm font-medium">{{ p.name }}</span>
            </div>
            <button
              type="button"
              class="opacity-0 transition group-hover:opacity-100 text-slate-400 hover:text-rose-500"
              @click.stop="removeProject(p.id)"
            >
              <Trash2 class="h-3.5 w-3.5" />
            </button>
          </div>
          <div class="mt-2 flex items-center justify-between text-[11px] text-slate-500">
            <span>{{ p.source_language }} → {{ p.target_language }}</span>
            <span>{{ p.counts.success }}/{{ p.counts.total }}</span>
          </div>
          <div class="mt-1.5 h-1 overflow-hidden rounded-full bg-slate-200 dark:bg-slate-700">
            <div
              class="h-full bg-indigo-500 transition-all"
              :style="{ width: `${p.counts.total ? Math.round((p.counts.success / p.counts.total) * 100) : 0}%` }"
            />
          </div>
        </div>
      </div>
    </aside>

    <!-- Main Workbench -->
    <section v-if="selectedProject" class="flex min-w-0 flex-1 flex-col overflow-hidden">
      <!-- Top Action & Status Bar -->
      <header class="space-y-3 border-b border-slate-200 bg-white px-6 py-4 dark:border-slate-800 dark:bg-slate-900">
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div class="min-w-0">
            <div class="flex items-center gap-2">
              <h1 class="truncate text-lg font-semibold">{{ selectedProject.name }}</h1>
              <span class="rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium uppercase text-slate-600 dark:bg-slate-800 dark:text-slate-300">
                {{ selectedProject.kind }}
              </span>
              <span class="rounded-full px-2 py-0.5 text-[11px] font-medium" :class="statusBadgeClass(selectedProject.run_status === 'running' ? 'translating' : selectedProject.run_status === 'completed' ? 'success' : 'waiting')">
                {{ selectedProject.run_status }}
              </span>
            </div>
            <p class="mt-0.5 text-xs text-slate-500">
              {{ selectedProject.source_language }} → {{ selectedProject.target_language }} ·
              成功 {{ selectedProject.counts.success }} · 失败 {{ selectedProject.counts.failure }} ·
              待翻 {{ selectedProject.counts.waiting }} · Tokens {{ selectedProject.token_usage.input + selectedProject.token_usage.output }}
            </p>
          </div>

          <div class="flex flex-wrap items-center gap-2">
            <select
              :value="selectedProject.config.provider"
              class="rounded-lg border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-800"
              @change="changeProjectProvider(($event.target as HTMLSelectElement).value)"
            >
              <option value="" disabled>选择 LLM Provider</option>
              <option v-for="name in providerNames" :key="name" :value="name">{{ name }}</option>
            </select>

            <button
              v-if="selectedProject.run_status !== 'running'"
              type="button"
              class="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-indigo-500"
              @click="startSelected"
            >
              <Play class="h-3.5 w-3.5" />
              <span>开始翻译</span>
            </button>
            <button
              v-else
              type="button"
              class="inline-flex items-center gap-1.5 rounded-lg bg-amber-500 px-3 py-1.5 text-xs font-medium text-white hover:bg-amber-400"
              @click="pauseSelected"
            >
              <Pause class="h-3.5 w-3.5" />
              <span>暂停</span>
            </button>

            <button
              v-if="selectedProject.counts.failure > 0"
              type="button"
              class="inline-flex items-center gap-1 rounded-lg border border-rose-200 px-2.5 py-1.5 text-xs font-medium text-rose-600 hover:bg-rose-50 dark:border-rose-900 dark:hover:bg-rose-950"
              @click="retryFailedSelected"
            >
              <RotateCcw class="h-3.5 w-3.5" />
              <span>重试失败 ({{ selectedProject.counts.failure }})</span>
            </button>
          </div>
        </div>

        <div class="flex flex-wrap items-center justify-between gap-3">
          <div class="flex flex-wrap items-center gap-2">
            <div class="flex rounded-lg bg-slate-100 p-0.5 text-xs dark:bg-slate-800">
              <button
                v-for="st in ['all', 'success', 'failure', 'translating', 'waiting']"
                :key="st"
                type="button"
                class="rounded-md px-2.5 py-1 capitalize transition"
                :class="statusFilter === st ? 'bg-white font-medium text-indigo-600 shadow-xs dark:bg-slate-700 dark:text-indigo-300' : 'text-slate-500'"
                @click="statusFilter = st; offset = 0"
              >
                {{ st }}
              </button>
            </div>

            <form class="relative" @submit.prevent="onSearchSubmit">
              <Search class="pointer-events-none absolute top-2 left-2.5 h-3.5 w-3.5 text-slate-400" />
              <input
                v-model="searchQuery"
                placeholder="搜索原文或译文..."
                class="w-48 rounded-lg border border-slate-200 bg-slate-50 py-1 pr-3 pl-8 text-xs outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-800"
              />
            </form>
          </div>

          <SubtitleExportBar
            :is-text-only="selectedProject.kind === 'text'"
            :build-url="(fmt, mode) => api.translateExportUrl(selectedProject!.id, fmt, mode)"
          />
        </div>

        <div class="h-1.5 overflow-hidden rounded-full bg-slate-100 dark:bg-slate-800">
          <div class="h-full bg-indigo-600 transition-all" :style="{ width: `${progressPct}%` }" />
        </div>
      </header>

      <!-- Items Table -->
      <div class="flex-1 overflow-y-auto p-4">
        <div class="overflow-hidden rounded-xl border border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900">
          <table class="w-full table-fixed text-left text-xs">
            <thead class="border-b border-slate-200 bg-slate-50 text-slate-500 dark:border-slate-800 dark:bg-slate-800/50">
              <tr>
                <th class="w-24 px-3 py-2.5">行 / 时间</th>
                <th class="w-20 px-3 py-2.5">状态</th>
                <th class="w-5/12 px-3 py-2.5">原文</th>
                <th class="w-5/12 px-3 py-2.5">译文（点击可校对）</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-slate-100 dark:divide-slate-800">
              <tr v-for="item in items" :key="`${item.file}:${item.line}`" class="align-top hover:bg-slate-50/70 dark:hover:bg-slate-800/30">
                <td class="px-3 py-2.5 font-mono text-[11px] text-slate-500">
                  <div>#{{ item.line }}</div>
                  <div v-if="item.start_ms != null" class="mt-0.5 text-[10px] text-slate-400">
                    {{ formatTimeMs(item.start_ms) }}
                  </div>
                </td>
                <td class="px-3 py-2.5">
                  <span class="inline-block rounded px-1.5 py-0.5 text-[10px] font-medium" :class="statusBadgeClass(item.status)">
                    {{ item.status }}
                  </span>
                </td>
                <td class="px-3 py-2.5 break-words whitespace-pre-wrap text-slate-700 dark:text-slate-200">
                  <span v-if="item.speaker" class="mr-1.5 rounded bg-slate-100 px-1 py-0.5 text-[10px] font-medium text-slate-600 dark:bg-slate-800 dark:text-slate-300">
                    {{ item.speaker }}
                  </span>
                  {{ item.source }}
                </td>
                <td class="px-3 py-2.5">
                  <div v-if="editingKey === `${item.file}:${item.line}`" class="flex items-start gap-1.5">
                    <textarea
                      v-model="editingDraft"
                      rows="2"
                      class="w-full rounded-lg border border-indigo-400 bg-white p-1.5 text-xs outline-none dark:bg-slate-800"
                    />
                    <button
                      type="button"
                      class="rounded-lg bg-indigo-600 p-1.5 text-white hover:bg-indigo-500"
                      @click="saveEdit(item)"
                    >
                      <Save class="h-3.5 w-3.5" />
                    </button>
                  </div>
                  <div
                    v-else
                    class="min-h-6 cursor-pointer rounded px-1 py-0.5 break-words whitespace-pre-wrap hover:bg-slate-100 dark:hover:bg-slate-800"
                    @click="startEdit(item)"
                  >
                    <span v-if="item.target" class="text-slate-900 dark:text-slate-100">{{ item.target }}</span>
                    <span v-else-if="item.reason" class="text-rose-500">错误: {{ item.reason }}</span>
                    <span v-else class="italic text-slate-400">等待翻译 / 点击手动输入</span>
                  </div>
                </td>
              </tr>
            </tbody>
          </table>
        </div>

        <!-- Pagination -->
        <div v-if="totalItems > limit" class="mt-3 flex items-center justify-between text-xs text-slate-500">
          <span>显示 {{ offset + 1 }} - {{ Math.min(offset + limit, totalItems) }} / 共 {{ totalItems }} 条</span>
          <div class="flex gap-2">
            <button
              type="button"
              :disabled="offset === 0"
              class="rounded-lg border border-slate-200 px-3 py-1 disabled:opacity-40 dark:border-slate-700"
              @click="offset = Math.max(0, offset - limit)"
            >
              上一页
            </button>
            <button
              type="button"
              :disabled="offset + limit >= totalItems"
              class="rounded-lg border border-slate-200 px-3 py-1 disabled:opacity-40 dark:border-slate-700"
              @click="offset += limit"
            >
              下一页
            </button>
          </div>
        </div>
      </div>
    </section>

    <section v-else class="flex flex-1 flex-col items-center justify-center gap-3 text-slate-400">
      <FileText class="h-10 w-10 opacity-40" />
      <p class="text-sm">选择左侧工程或新建一个翻译工程</p>
    </section>

    <!-- New Project Modal -->
    <div v-if="showNewDialog" class="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4">
      <div class="w-full max-w-lg rounded-2xl border border-slate-200 bg-white p-6 shadow-2xl dark:border-slate-800 dark:bg-slate-900">
        <h2 class="mb-4 text-base font-semibold">新建翻译工程</h2>
        <div class="space-y-3.5 text-xs">
          <label class="block">
            <span class="mb-1 block font-medium text-slate-600 dark:text-slate-300">工程名称（留空自动取文件名）</span>
            <input v-model="newName" class="w-full rounded-lg border border-slate-300 bg-slate-50 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
          </label>

          <div class="grid grid-cols-2 gap-3">
            <label class="block">
              <span class="mb-1 block font-medium text-slate-600 dark:text-slate-300">源语言</span>
              <select v-model="newSourceLang" class="w-full rounded-lg border border-slate-300 bg-slate-50 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800">
                <option v-for="l in store.languages" :key="l.code" :value="l.code">{{ l.name }}</option>
              </select>
            </label>
            <label class="block">
              <span class="mb-1 block font-medium text-slate-600 dark:text-slate-300">目标语言</span>
              <select v-model="newTargetLang" class="w-full rounded-lg border border-slate-300 bg-slate-50 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800">
                <option v-for="l in store.languages" :key="l.code" :value="l.code">{{ l.name }}</option>
              </select>
            </label>
          </div>

          <div class="grid grid-cols-3 gap-3">
            <label class="col-span-2 block">
              <span class="mb-1 block font-medium text-slate-600 dark:text-slate-300">LLM Provider</span>
              <select v-model="newProvider" class="w-full rounded-lg border border-slate-300 bg-slate-50 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800">
                <option value="">暂不指定</option>
                <option v-for="name in providerNames" :key="name" :value="name">{{ name }}</option>
              </select>
            </label>
            <label class="block">
              <span class="mb-1 block font-medium text-slate-600 dark:text-slate-300">并发数</span>
              <input v-model.number="newTaskLimit" type="number" min="1" max="32" class="w-full rounded-lg border border-slate-300 bg-slate-50 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
            </label>
          </div>

          <div class="rounded-xl border border-dashed border-slate-300 p-4 text-center dark:border-slate-700">
            <label class="inline-flex cursor-pointer items-center gap-2 rounded-lg bg-slate-100 px-3.5 py-2 font-medium text-slate-700 hover:bg-slate-200 dark:bg-slate-800 dark:text-slate-200">
              <Upload class="h-4 w-4" />
              <span>上传文件 (.txt / .srt / .vtt / .ass)</span>
              <input type="file" multiple accept=".txt,.srt,.vtt,.ass,.ssa,.md" class="hidden" @change="onFileInputChange" />
            </label>
            <p v-if="uploadFiles.length > 0" class="mt-2 text-emerald-600 dark:text-emerald-400">
              <Check class="mr-1 inline h-3.5 w-3.5" /> 已选择 {{ uploadFiles.length }} 个文件
            </p>

            <div v-if="desktopCapable" class="mt-3 flex justify-center gap-2 border-t border-slate-200 pt-3 dark:border-slate-800">
              <button
                type="button"
                class="inline-flex items-center gap-1.5 rounded-lg border border-indigo-200 px-3 py-1.5 text-indigo-600 hover:bg-indigo-50 dark:border-indigo-900 dark:text-indigo-300"
                @click="importFromDesktop(false)"
              >
                <FileText class="h-3.5 w-3.5" />
                <span>桌面端直接选文件</span>
              </button>
              <button
                type="button"
                class="inline-flex items-center gap-1.5 rounded-lg border border-indigo-200 px-3 py-1.5 text-indigo-600 hover:bg-indigo-50 dark:border-indigo-900 dark:text-indigo-300"
                @click="importFromDesktop(true)"
              >
                <FolderOpen class="h-3.5 w-3.5" />
                <span>桌面端直接选文件夹</span>
              </button>
            </div>
          </div>
        </div>

        <div class="mt-5 flex justify-end gap-2">
          <button
            type="button"
            class="rounded-lg border border-slate-200 px-4 py-2 text-xs font-medium dark:border-slate-700"
            @click="showNewDialog = false"
          >
            取消
          </button>
          <button
            type="button"
            :disabled="creating || uploadFiles.length === 0"
            class="rounded-lg bg-indigo-600 px-4 py-2 text-xs font-medium text-white hover:bg-indigo-500 disabled:opacity-50"
            @click="submitUploadProject"
          >
            {{ creating ? '创建中...' : '上传并创建' }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
