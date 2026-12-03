<script setup lang="ts">
import {
  Captions,
  Cloud,
  Cpu,
  FileAudio,
  FolderOpen,
  Languages,
  Play,
  Plus,
  RefreshCw,
  Save,
  Square,
  Trash2,
  Upload,
} from 'lucide-vue-next'
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import SubtitleExportBar from '@/components/SubtitleExportBar.vue'
import { api, formatTimeMs, parseTimeInputMs, sseHub } from '@/lib/api'
import { isTauriDesktop, pickLocalFile } from '@/lib/desktop'
import { useSystemStore } from '@/stores/system'
import type {
  SubtitleProject,
  SubtitleProjectSummary,
  TranscribeParams,
  TranscriptSegment,
} from '@/types/api'

const store = useSystemStore()
const router = useRouter()

const projects = ref<SubtitleProjectSummary[]>([])
const selectedId = ref<string | null>(null)
const current = ref<SubtitleProject | null>(null)
const uploading = ref(false)
const dirty = ref(false)
const saving = ref(false)

// Media player sync
const mediaEl = ref<HTMLMediaElement | null>(null)
const currentTimeMs = ref(0)

// Transcribe form
const params = ref<TranscribeParams>({
  backend: 'cloud',
  asr_provider: '',
  local_model: 'whisper-small',
  language: 'auto',
  enable_diarize: false,
  max_speakers: null,
  enable_vad: true,
  use_gpu: true,
  prompt: '',
})

// Send to translate dialog
const showSendDialog = ref(false)
const sendTargetLang = ref('zh-Hans')
const sendProvider = ref('')

const asrProviderNames = computed(() => Object.keys(store.asrProviders))
const llmProviderNames = computed(() => Object.keys(store.llmProviders))
const localAsrModels = computed(() => store.models.filter((m) => m.category === 'asr'))
const desktopCapable = computed(() => isTauriDesktop() && !!store.info?.capabilities.desktop_native_fs)

const isRunning = computed(
  () => current.value?.status === 'preparing' || current.value?.status === 'transcribing',
)

const activeSegmentId = computed(() => {
  if (!current.value) return null
  const t = currentTimeMs.value
  const hit = current.value.segments.find((s) => t >= s.start_ms && t <= s.end_ms)
  return hit?.id ?? null
})

let unsubSse: (() => void) | null = null

async function loadProjects() {
  projects.value = await api.listSubtitleProjects()
  if (!selectedId.value && projects.value.length > 0) {
    selectedId.value = projects.value[0].id
  }
}

async function loadCurrent() {
  if (!selectedId.value) {
    current.value = null
    return
  }
  current.value = await api.getSubtitleProject(selectedId.value)
  dirty.value = false
  if (current.value.last_params) {
    params.value = { ...params.value, ...current.value.last_params }
  }
  if (!params.value.asr_provider && asrProviderNames.value.length > 0) {
    params.value.asr_provider = store.preferences.default_asr_provider || asrProviderNames.value[0]
  }
}

onMounted(async () => {
  params.value.backend = store.localAsrEnabled ? 'local' : 'cloud'
  params.value.asr_provider = store.preferences.default_asr_provider || asrProviderNames.value[0] || ''
  params.value.local_model = store.preferences.default_local_asr_model || 'whisper-small'
  sendProvider.value = store.preferences.default_llm_provider || llmProviderNames.value[0] || ''

  await loadProjects()
  await loadCurrent()

  unsubSse = sseHub.subscribe((ev) => {
    if (ev.topic !== 'subtitle') return
    const pid = String(ev.payload.project_id ?? '')
    if (!pid) return

    if (ev.kind === 'progress' && current.value && current.value.id === pid) {
      current.value.status = (ev.payload.status as SubtitleProject['status']) ?? current.value.status
      current.value.progress = Number(ev.payload.progress ?? current.value.progress)
      current.value.stage_label = String(ev.payload.stage_label ?? '')
    } else if (ev.kind === 'segment' && current.value && current.value.id === pid) {
      const seg = ev.payload.segment as TranscriptSegment
      if (seg) {
        const idx = current.value.segments.findIndex((s) => s.id === seg.id)
        if (idx >= 0) current.value.segments[idx] = seg
        else current.value.segments.push(seg)
      }
    } else if (ev.kind === 'completed') {
      void loadProjects()
      if (current.value && current.value.id === pid) {
        void loadCurrent()
      }
    }
  })
})

onUnmounted(() => {
  unsubSse?.()
})

watch(selectedId, () => {
  currentTimeMs.value = 0
  void loadCurrent()
})

async function onUploadFile(e: Event) {
  const input = e.target as HTMLInputElement
  const file = input.files?.[0]
  if (!file) return
  uploading.value = true
  try {
    const form = new FormData()
    form.set('file', file, file.name)
    const created = await api.uploadSubtitleProject(form)
    await loadProjects()
    selectedId.value = created.id
    current.value = created
    store.notify(`已导入: ${created.name}`, 'success')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '上传失败', 'error')
  } finally {
    uploading.value = false
    input.value = ''
  }
}

async function importDesktopMedia() {
  const chosen = await pickLocalFile([
    'mp4',
    'mkv',
    'mov',
    'webm',
    'mp3',
    'wav',
    'm4a',
    'flac',
    'ogg',
    'srt',
    'vtt',
    'ass',
  ])
  if (!chosen) return
  uploading.value = true
  try {
    const created = await api.importSubtitleLocalPath(chosen)
    await loadProjects()
    selectedId.value = created.id
    current.value = created
    store.notify(`已从本地导入: ${created.name}`, 'success')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '导入失败', 'error')
  } finally {
    uploading.value = false
  }
}

async function startTranscribe() {
  if (!current.value) return
  try {
    const sum = await api.startTranscribe(current.value.id, params.value)
    current.value.status = sum.status
    current.value.progress = sum.progress
    current.value.stage_label = sum.stage_label
    current.value.error_message = null
    current.value.segments = []
    store.notify('已开始语音转写', 'info')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '转写启动失败', 'error')
  }
}

async function cancelTranscribe() {
  if (!current.value) return
  await api.cancelTranscribe(current.value.id)
  store.notify('已请求取消转写', 'info')
}

function seekTo(ms: number) {
  if (!mediaEl.value) return
  mediaEl.value.currentTime = Math.max(0, ms / 1000)
  void mediaEl.value.play().catch(() => {})
}

function onTimeUpdate() {
  if (mediaEl.value) {
    currentTimeMs.value = Math.round(mediaEl.value.currentTime * 1000)
  }
}

function updateCueTime(seg: TranscriptSegment, field: 'start_ms' | 'end_ms', raw: string) {
  const parsed = parseTimeInputMs(raw)
  if (parsed != null) {
    seg[field] = parsed
    dirty.value = true
  }
}

function addCue() {
  if (!current.value) return
  const last = current.value.segments[current.value.segments.length - 1]
  const start = last ? last.end_ms + 200 : 0
  current.value.segments.push({
    id: current.value.segments.length + 1,
    start_ms: start,
    end_ms: start + 2500,
    text: '',
    translation: null,
    speaker_id: null,
  })
  dirty.value = true
}

function removeCue(idx: number) {
  if (!current.value) return
  current.value.segments.splice(idx, 1)
  dirty.value = true
}

async function saveEdits() {
  if (!current.value) return
  saving.value = true
  try {
    current.value = await api.updateSubtitleSegments(
      current.value.id,
      current.value.segments,
      current.value.speakers,
    )
    dirty.value = false
    await loadProjects()
    store.notify('字幕修改已保存', 'success')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '保存失败', 'error')
  } finally {
    saving.value = false
  }
}

async function sendToTranslate() {
  if (!current.value) return
  try {
    const trProj = await api.sendSubtitleToTranslate(current.value.id, {
      target_language: sendTargetLang.value,
      provider: sendProvider.value,
    })
    current.value.linked_translate_project_id = trProj.id
    showSendDialog.value = false
    store.notify(`已发送到翻译工作台: ${trProj.name}`, 'success')
    await router.push({ path: '/translate', query: { project: trProj.id } })
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '发送失败', 'error')
  }
}

async function syncFromTranslate() {
  if (!current.value) return
  try {
    current.value = await api.syncSubtitleFromTranslate(current.value.id)
    await loadProjects()
    store.notify('已将翻译工程的译文同步回字幕', 'success')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '同步失败', 'error')
  }
}

async function removeProject(id: string) {
  await api.deleteSubtitleProject(id)
  projects.value = projects.value.filter((p) => p.id !== id)
  if (selectedId.value === id) {
    selectedId.value = projects.value[0]?.id ?? null
  }
  store.notify('已删除字幕项目', 'info')
}
</script>

<template>
  <div class="flex flex-1 overflow-hidden">
    <!-- Left Project List -->
    <aside class="flex w-72 shrink-0 flex-col border-r border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900">
      <div class="flex items-center justify-between gap-2 border-b border-slate-200 px-3.5 py-3 dark:border-slate-800">
        <h2 class="text-sm font-semibold">字幕项目</h2>
        <div class="flex items-center gap-1">
          <label class="inline-flex cursor-pointer items-center gap-1 rounded-lg bg-emerald-600 px-2.5 py-1.5 text-xs font-medium text-white hover:bg-emerald-500">
            <Upload class="h-3.5 w-3.5" />
            <span>{{ uploading ? '上传中...' : '上传' }}</span>
            <input
              type="file"
              accept="audio/*,video/*,.srt,.vtt,.ass,.ssa"
              class="hidden"
              :disabled="uploading"
              @change="onUploadFile"
            />
          </label>
          <button
            v-if="desktopCapable"
            type="button"
            title="从本地路径导入"
            class="rounded-lg border border-slate-200 p-1.5 text-slate-600 hover:bg-slate-100 dark:border-slate-700 dark:text-slate-300"
            @click="importDesktopMedia"
          >
            <FolderOpen class="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      <div class="flex-1 space-y-1.5 overflow-y-auto p-2.5">
        <div v-if="projects.length === 0" class="p-6 text-center text-xs text-slate-400">
          上传音频/视频开始 AI 转写，或直接导入 SRT / VTT / ASS 字幕文件
        </div>
        <div
          v-for="p in projects"
          :key="p.id"
          class="group cursor-pointer rounded-xl border p-3 transition"
          :class="
            p.id === selectedId
              ? 'border-emerald-400 bg-emerald-50/50 dark:border-emerald-700 dark:bg-emerald-950/30'
              : 'border-slate-200 bg-white hover:border-slate-300 dark:border-slate-800 dark:bg-slate-900'
          "
          @click="selectedId = p.id"
        >
          <div class="flex items-start justify-between gap-2">
            <div class="flex min-w-0 items-center gap-1.5">
              <FileAudio class="h-4 w-4 shrink-0 text-emerald-500" />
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
          <div class="mt-1.5 flex items-center justify-between text-[11px] text-slate-500">
            <span>{{ p.segment_count }} 条字幕 · {{ p.translated_count }} 译文</span>
            <span class="uppercase">{{ p.status }}</span>
          </div>
        </div>
      </div>
    </aside>

    <!-- Main Subtitle Workbench -->
    <section v-if="current" class="flex min-w-0 flex-1 flex-col overflow-hidden">
      <!-- Top Bar -->
      <header class="space-y-3 border-b border-slate-200 bg-white px-5 py-3.5 dark:border-slate-800 dark:bg-slate-900">
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div class="min-w-0">
            <h1 class="truncate text-base font-semibold">{{ current.name }}</h1>
            <p class="text-xs text-slate-500">
              {{ current.segments.length }} 条字幕
              <span v-if="current.detected_language"> · 检测语言: {{ current.detected_language }}</span>
              <span v-if="current.media?.duration_ms"> · 时长 {{ formatTimeMs(current.media.duration_ms) }}</span>
            </p>
          </div>

          <div class="flex flex-wrap items-center gap-2">
            <button
              v-if="dirty"
              type="button"
              :disabled="saving"
              class="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-indigo-500"
              @click="saveEdits"
            >
              <Save class="h-3.5 w-3.5" />
              <span>{{ saving ? '保存中...' : '保存修改' }}</span>
            </button>

            <button
              type="button"
              :disabled="current.segments.length === 0"
              class="inline-flex items-center gap-1.5 rounded-lg border border-indigo-200 bg-indigo-50 px-3 py-1.5 text-xs font-medium text-indigo-700 hover:bg-indigo-100 disabled:opacity-40 dark:border-indigo-900 dark:bg-indigo-950/60 dark:text-indigo-300"
              @click="showSendDialog = true"
            >
              <Languages class="h-3.5 w-3.5" />
              <span>发送到翻译</span>
            </button>

            <button
              v-if="current.linked_translate_project_id"
              type="button"
              class="inline-flex items-center gap-1.5 rounded-lg border border-emerald-200 bg-emerald-50 px-3 py-1.5 text-xs font-medium text-emerald-700 hover:bg-emerald-100 dark:border-emerald-900 dark:bg-emerald-950/60 dark:text-emerald-300"
              @click="syncFromTranslate"
            >
              <RefreshCw class="h-3.5 w-3.5" />
              <span>同步译文</span>
            </button>

            <SubtitleExportBar
              :disabled="current.segments.length === 0"
              :build-url="(fmt, mode) => api.subtitleExportUrl(current!.id, fmt, mode)"
            />
          </div>
        </div>

        <!-- Transcription Controls (when media exists) -->
        <div
          v-if="current.media"
          class="flex flex-wrap items-center gap-2.5 rounded-xl bg-slate-50 p-3 text-xs dark:bg-slate-800/60"
        >
          <div class="flex rounded-lg bg-white p-0.5 shadow-2xs dark:bg-slate-900">
            <button
              type="button"
              class="inline-flex items-center gap-1 rounded-md px-2.5 py-1 transition"
              :class="params.backend === 'cloud' ? 'bg-indigo-600 text-white' : 'text-slate-500'"
              @click="params.backend = 'cloud'"
            >
              <Cloud class="h-3.5 w-3.5" />
              <span>云端 ASR</span>
            </button>
            <button
              type="button"
              class="inline-flex items-center gap-1 rounded-md px-2.5 py-1 transition"
              :class="params.backend === 'local' ? 'bg-indigo-600 text-white' : 'text-slate-500'"
              @click="params.backend = 'local'"
            >
              <Cpu class="h-3.5 w-3.5" />
              <span>本地离线</span>
            </button>
          </div>

          <select
            v-if="params.backend === 'cloud'"
            v-model="params.asr_provider"
            class="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 dark:border-slate-700 dark:bg-slate-900"
          >
            <option value="" disabled>选择云端 ASR Provider</option>
            <option v-for="name in asrProviderNames" :key="name" :value="name">{{ name }}</option>
          </select>

          <select
            v-else
            v-model="params.local_model"
            class="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 dark:border-slate-700 dark:bg-slate-900"
          >
            <option v-for="m in localAsrModels" :key="m.id" :value="m.id">
              {{ m.id }} ({{ m.engine }}){{ m.downloaded ? ' ✓' : '' }}
            </option>
          </select>

          <select
            v-model="params.language"
            class="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 dark:border-slate-700 dark:bg-slate-900"
          >
            <option value="auto">自动检测语言</option>
            <option value="zh">中文</option>
            <option value="en">English</option>
            <option value="ja">日本語</option>
            <option value="ko">한국어</option>
            <option value="fr">Français</option>
            <option value="de">Deutsch</option>
            <option value="es">Español</option>
            <option value="ru">Русский</option>
          </select>

          <label v-if="params.backend === 'local'" class="inline-flex items-center gap-1.5 text-slate-600 dark:text-slate-300">
            <input v-model="params.enable_diarize" type="checkbox" class="rounded" />
            <span>说话人分离</span>
          </label>

          <button
            v-if="!isRunning"
            type="button"
            class="ml-auto inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3.5 py-1.5 font-medium text-white hover:bg-indigo-500"
            @click="startTranscribe"
          >
            <Play class="h-3.5 w-3.5" />
            <span>开始转写</span>
          </button>
          <button
            v-else
            type="button"
            class="ml-auto inline-flex items-center gap-1.5 rounded-lg bg-rose-600 px-3.5 py-1.5 font-medium text-white hover:bg-rose-500"
            @click="cancelTranscribe"
          >
            <Square class="h-3.5 w-3.5" />
            <span>取消 ({{ current.progress }}%)</span>
          </button>
        </div>

        <div v-if="isRunning" class="space-y-1">
          <div class="flex justify-between text-[11px] text-slate-500">
            <span>{{ current.stage_label || '处理中...' }}</span>
            <span>{{ current.progress }}%</span>
          </div>
          <div class="h-1.5 overflow-hidden rounded-full bg-slate-200 dark:bg-slate-700">
            <div class="h-full bg-emerald-500 transition-all" :style="{ width: `${current.progress}%` }" />
          </div>
        </div>

        <p v-if="current.error_message" class="rounded-lg bg-rose-50 px-3 py-2 text-xs text-rose-600 dark:bg-rose-950/60 dark:text-rose-300">
          {{ current.error_message }}
        </p>
      </header>

      <!-- Workspace Body: Player + Subtitle Cue Editor -->
      <div class="flex min-h-0 flex-1 flex-col gap-4 overflow-hidden p-4 lg:flex-row">
        <!-- Media Preview Column -->
        <div v-if="current.media" class="flex w-full shrink-0 flex-col gap-3 lg:w-80">
          <div class="overflow-hidden rounded-xl border border-slate-200 bg-black dark:border-slate-800">
            <video
              v-if="current.media.has_video"
              ref="mediaEl"
              :src="api.subtitleMediaUrl(current.id)"
              controls
              class="aspect-video w-full"
              @timeupdate="onTimeUpdate"
            />
            <audio
              v-else
              ref="mediaEl"
              :src="api.subtitleMediaUrl(current.id)"
              controls
              class="w-full p-3"
              @timeupdate="onTimeUpdate"
            />
          </div>

          <!-- Speakers Panel -->
          <div v-if="current.speakers.length > 0" class="rounded-xl border border-slate-200 bg-white p-3 dark:border-slate-800 dark:bg-slate-900">
            <h3 class="mb-2 text-xs font-semibold text-slate-600 dark:text-slate-300">说话人标签</h3>
            <div class="space-y-2">
              <div v-for="sp in current.speakers" :key="sp.id" class="flex items-center gap-2">
                <span class="h-3 w-3 shrink-0 rounded-full" :style="{ backgroundColor: sp.color }" />
                <input
                  v-model="sp.name"
                  class="w-full rounded border border-slate-200 bg-slate-50 px-2 py-1 text-xs dark:border-slate-700 dark:bg-slate-800"
                  @input="dirty = true"
                />
              </div>
            </div>
          </div>
        </div>

        <!-- Segments Editor -->
        <div class="flex min-h-0 flex-1 flex-col overflow-hidden rounded-xl border border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900">
          <div class="flex items-center justify-between border-b border-slate-200 px-4 py-2.5 text-xs dark:border-slate-800">
            <span class="font-medium text-slate-600 dark:text-slate-300">字幕列表（点击时间轴跳转播放，支持原文/译文行内编辑）</span>
            <button
              type="button"
              class="inline-flex items-center gap-1 rounded-md border border-slate-200 px-2 py-1 hover:bg-slate-50 dark:border-slate-700 dark:hover:bg-slate-800"
              @click="addCue"
            >
              <Plus class="h-3 w-3" />
              <span>新增一条</span>
            </button>
          </div>

          <div class="flex-1 divide-y divide-slate-100 overflow-y-auto dark:divide-slate-800">
            <div v-if="current.segments.length === 0" class="p-10 text-center text-xs text-slate-400">
              尚未生成字幕，请在上方选择云端或本地引擎后点击「开始转写」
            </div>

            <div
              v-for="(seg, idx) in current.segments"
              :key="seg.id"
              class="space-y-2 p-3 transition"
              :class="activeSegmentId === seg.id ? 'bg-emerald-50/70 dark:bg-emerald-950/30' : ''"
            >
              <div class="flex flex-wrap items-center gap-2 text-[11px]">
                <button
                  type="button"
                  class="rounded bg-slate-100 px-1.5 py-0.5 font-mono text-slate-600 hover:bg-indigo-100 hover:text-indigo-700 dark:bg-slate-800 dark:text-slate-300"
                  @click="seekTo(seg.start_ms)"
                >
                  #{{ idx + 1 }} ▶
                </button>
                <input
                  :value="formatTimeMs(seg.start_ms)"
                  class="w-24 rounded border border-slate-200 bg-slate-50 px-1.5 py-0.5 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-800"
                  @change="updateCueTime(seg, 'start_ms', ($event.target as HTMLInputElement).value)"
                />
                <span class="text-slate-400">→</span>
                <input
                  :value="formatTimeMs(seg.end_ms)"
                  class="w-24 rounded border border-slate-200 bg-slate-50 px-1.5 py-0.5 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-800"
                  @change="updateCueTime(seg, 'end_ms', ($event.target as HTMLInputElement).value)"
                />
                <select
                  v-if="current.speakers.length > 0"
                  v-model="seg.speaker_id"
                  class="rounded border border-slate-200 bg-slate-50 px-1.5 py-0.5 text-[11px] dark:border-slate-700 dark:bg-slate-800"
                  @change="dirty = true"
                >
                  <option :value="null">无说话人</option>
                  <option v-for="sp in current.speakers" :key="sp.id" :value="sp.id">{{ sp.name }}</option>
                </select>
                <button
                  type="button"
                  class="ml-auto text-slate-400 hover:text-rose-500"
                  @click="removeCue(idx)"
                >
                  <Trash2 class="h-3.5 w-3.5" />
                </button>
              </div>

              <div class="grid gap-2 md:grid-cols-2">
                <textarea
                  v-model="seg.text"
                  rows="2"
                  placeholder="原文..."
                  class="w-full rounded-lg border border-slate-200 bg-slate-50/70 p-2 text-xs outline-none focus:border-indigo-400 dark:border-slate-700 dark:bg-slate-800/70"
                  @input="dirty = true"
                />
                <textarea
                  :value="seg.translation ?? ''"
                  rows="2"
                  placeholder="译文（可手动填写或从翻译工作台同步）..."
                  class="w-full rounded-lg border border-slate-200 bg-slate-50/70 p-2 text-xs outline-none focus:border-emerald-400 dark:border-slate-700 dark:bg-slate-800/70"
                  @input="seg.translation = ($event.target as HTMLTextAreaElement).value || null; dirty = true"
                />
              </div>
            </div>
          </div>
        </div>
      </div>
    </section>

    <section v-else class="flex flex-1 flex-col items-center justify-center gap-3 text-slate-400">
      <Captions class="h-10 w-10 opacity-40" />
      <p class="text-sm">上传音视频或字幕文件开始处理</p>
    </section>

    <!-- Send to Translate Modal -->
    <div v-if="showSendDialog" class="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4">
      <div class="w-full max-w-md rounded-2xl border border-slate-200 bg-white p-6 shadow-2xl dark:border-slate-800 dark:bg-slate-900">
        <h2 class="mb-4 text-base font-semibold">发送字幕到翻译工作台</h2>
        <div class="space-y-3 text-xs">
          <label class="block">
            <span class="mb-1 block font-medium text-slate-600 dark:text-slate-300">目标语言</span>
            <select v-model="sendTargetLang" class="w-full rounded-lg border border-slate-300 bg-slate-50 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800">
              <option v-for="l in store.languages" :key="l.code" :value="l.code">{{ l.name }}</option>
            </select>
          </label>
          <label class="block">
            <span class="mb-1 block font-medium text-slate-600 dark:text-slate-300">LLM Provider</span>
            <select v-model="sendProvider" class="w-full rounded-lg border border-slate-300 bg-slate-50 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800">
              <option value="">暂不指定</option>
              <option v-for="name in llmProviderNames" :key="name" :value="name">{{ name }}</option>
            </select>
          </label>
        </div>
        <div class="mt-5 flex justify-end gap-2">
          <button type="button" class="rounded-lg border border-slate-200 px-4 py-2 text-xs dark:border-slate-700" @click="showSendDialog = false">
            取消
          </button>
          <button type="button" class="rounded-lg bg-indigo-600 px-4 py-2 text-xs font-medium text-white hover:bg-indigo-500" @click="sendToTranslate">
            创建并跳转翻译
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
