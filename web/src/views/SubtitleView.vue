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
  Switch,
  Tabs,
  TabsList,
  TabsTrigger,
  Textarea,
} from '@/components/ui'
import { api, formatTimeMs, parseTimeInputMs, sseHub } from '@/lib/api'
import { isTauriDesktop, pickLocalFile } from '@/lib/desktop'
import { useSystemStore } from '@/stores/system'
import type {
  AsrBackendKind,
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
const uploadInputRef = ref<HTMLInputElement | null>(null)

// Media player sync
const mediaEl = ref<HTMLMediaElement | null>(null)
const currentTimeMs = ref(0)

// Transcribe form
const params = ref<TranscribeParams>({
  backend: 'local',
  asr_provider: '',
  local_model: 'sense-voice',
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

const asrLanguages = [
  { value: 'auto', label: '自动检测语言' },
  { value: 'zh', label: '中文' },
  { value: 'en', label: 'English' },
  { value: 'ja', label: '日本語' },
  { value: 'ko', label: '한국어' },
  { value: 'fr', label: 'Français' },
  { value: 'de', label: 'Deutsch' },
  { value: 'es', label: 'Español' },
  { value: 'ru', label: 'Русский' },
]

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
  if (!localAsrModels.value.some((m) => m.id === params.value.local_model)) {
    params.value.local_model = localAsrModels.value[0]?.id ?? 'sense-voice'
  }
}

onMounted(async () => {
  params.value.backend = store.localAsrEnabled ? 'local' : 'cloud'
  params.value.asr_provider = store.preferences.default_asr_provider || asrProviderNames.value[0] || ''
  params.value.local_model = store.preferences.default_local_asr_model || 'sense-voice'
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

function triggerUpload() {
  uploadInputRef.value?.click()
}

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

function setSpeaker(seg: TranscriptSegment, val: string) {
  seg.speaker_id = val === '__none__' ? null : val
  dirty.value = true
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
    <aside class="flex w-72 shrink-0 flex-col border-r border-border bg-card">
      <div class="flex items-center justify-between gap-2 border-b border-border px-3.5 py-3">
        <h2 class="text-sm font-semibold">字幕项目</h2>
        <div class="flex items-center gap-1">
          <input
            ref="uploadInputRef"
            type="file"
            accept="audio/*,video/*,.srt,.vtt,.ass,.ssa"
            class="hidden"
            :disabled="uploading"
            @change="onUploadFile"
          />
          <Button size="xs" :loading="uploading" @click="triggerUpload">
            <Upload v-if="!uploading" class="size-3.5" />
            <span>{{ uploading ? '上传中' : '上传' }}</span>
          </Button>
          <Button
            v-if="desktopCapable"
            variant="outline"
            size="icon-xs"
            title="从本地路径导入"
            @click="importDesktopMedia"
          >
            <FolderOpen class="size-3.5" />
          </Button>
        </div>
      </div>

      <div class="flex-1 space-y-2 overflow-y-auto p-2.5">
        <div v-if="projects.length === 0" class="p-6 text-center text-xs text-muted-foreground">
          上传音频/视频开始 AI 转写，或直接导入 SRT / VTT / ASS 字幕文件
        </div>
        <Card
          v-for="p in projects"
          :key="p.id"
          class="group cursor-pointer p-3 transition"
          :class="p.id === selectedId ? 'border-foreground/40 bg-accent/50' : 'hover:border-foreground/20'"
          @click="selectedId = p.id"
        >
          <div class="flex items-start justify-between gap-2">
            <div class="flex min-w-0 items-center gap-1.5">
              <FileAudio class="size-4 shrink-0 text-muted-foreground" />
              <span class="truncate text-sm font-medium">{{ p.name }}</span>
            </div>
            <Button
              variant="ghost"
              size="icon-xs"
              class="size-6 opacity-0 transition group-hover:opacity-100"
              @click.stop="removeProject(p.id)"
            >
              <Trash2 class="size-3.5 text-destructive" />
            </Button>
          </div>
          <div class="mt-1.5 flex items-center justify-between text-[11px] text-muted-foreground">
            <span>{{ p.segment_count }} 条字幕 · {{ p.translated_count }} 译文</span>
            <Badge variant="secondary" class="text-[10px] uppercase">{{ p.status }}</Badge>
          </div>
        </Card>
      </div>
    </aside>

    <!-- Main Subtitle Workbench -->
    <section v-if="current" class="flex min-w-0 flex-1 flex-col overflow-hidden">
      <header class="space-y-3 border-b border-border bg-card px-5 py-3.5">
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div class="min-w-0">
            <h1 class="truncate text-base font-semibold tracking-tight">{{ current.name }}</h1>
            <p class="text-xs text-muted-foreground">
              {{ current.segments.length }} 条字幕
              <span v-if="current.detected_language"> · 检测语言: {{ current.detected_language }}</span>
              <span v-if="current.media?.duration_ms"> · 时长 {{ formatTimeMs(current.media.duration_ms) }}</span>
            </p>
          </div>

          <div class="flex flex-wrap items-center gap-2">
            <Button v-if="dirty" size="sm" :loading="saving" @click="saveEdits">
              <Save v-if="!saving" class="size-3.5" />
              <span>保存修改</span>
            </Button>

            <Button
              variant="secondary"
              size="sm"
              :disabled="current.segments.length === 0"
              @click="showSendDialog = true"
            >
              <Languages class="size-3.5" />
              <span>发送到翻译</span>
            </Button>

            <Button
              v-if="current.linked_translate_project_id"
              variant="outline"
              size="sm"
              @click="syncFromTranslate"
            >
              <RefreshCw class="size-3.5" />
              <span>同步译文</span>
            </Button>

            <SubtitleExportBar
              :disabled="current.segments.length === 0"
              :build-url="(fmt, mode) => api.subtitleExportUrl(current!.id, fmt, mode)"
            />
          </div>
        </div>

        <!-- Transcription Controls -->
        <div
          v-if="current.media"
          class="flex flex-wrap items-center gap-2.5 rounded-lg border border-border bg-muted/40 p-2.5 text-xs"
        >
          <Tabs
            :model-value="params.backend"
            @update:model-value="params.backend = $event as AsrBackendKind"
          >
            <TabsList>
              <TabsTrigger value="local">
                <Cpu class="size-3.5" />
                <span>本地 ONNX</span>
              </TabsTrigger>
              <TabsTrigger value="cloud">
                <Cloud class="size-3.5" />
                <span>云端 ASR</span>
              </TabsTrigger>
            </TabsList>
          </Tabs>

          <Select v-if="params.backend === 'cloud'" v-model="params.asr_provider">
            <SelectTrigger size="sm" class="w-44">
              <SelectValue placeholder="选择云端 ASR Provider" />
            </SelectTrigger>
            <SelectContent>
              <SelectItem v-for="name in asrProviderNames" :key="name" :value="name">
                {{ name }}
              </SelectItem>
            </SelectContent>
          </Select>

          <Select v-else v-model="params.local_model">
            <SelectTrigger size="sm" class="w-52">
              <SelectValue placeholder="选择本地模型" />
            </SelectTrigger>
            <SelectContent>
              <SelectItem v-for="m in localAsrModels" :key="m.id" :value="m.id">
                {{ m.id }} ({{ m.engine }}){{ m.downloaded ? ' ✓' : '' }}
              </SelectItem>
            </SelectContent>
          </Select>

          <Select v-model="params.language">
            <SelectTrigger size="sm" class="w-32">
              <SelectValue placeholder="语言" />
            </SelectTrigger>
            <SelectContent>
              <SelectItem v-for="l in asrLanguages" :key="l.value" :value="l.value">
                {{ l.label }}
              </SelectItem>
            </SelectContent>
          </Select>

          <div v-if="params.backend === 'local'" class="flex items-center gap-2 px-1">
            <Switch id="diarize-switch" v-model="params.enable_diarize" />
            <Label for="diarize-switch" class="cursor-pointer">说话人分离</Label>
          </div>

          <Button v-if="!isRunning" size="sm" class="ml-auto" @click="startTranscribe">
            <Play class="size-3.5" />
            <span>开始转写</span>
          </Button>
          <Button v-else size="sm" variant="destructive" class="ml-auto" @click="cancelTranscribe">
            <Square class="size-3.5" />
            <span>取消 ({{ current.progress }}%)</span>
          </Button>
        </div>

        <div v-if="isRunning" class="space-y-1">
          <div class="flex justify-between text-[11px] text-muted-foreground">
            <span>{{ current.stage_label || '处理中...' }}</span>
            <span>{{ current.progress }}%</span>
          </div>
          <Progress :model-value="current.progress" />
        </div>

        <div
          v-if="current.error_message"
          class="rounded-md border border-destructive/30 bg-destructive/10 px-3 py-2 text-xs text-destructive"
        >
          {{ current.error_message }}
        </div>
      </header>

      <!-- Workspace Body: Player + Subtitle Cue Editor -->
      <div class="flex min-h-0 flex-1 flex-col gap-4 overflow-hidden p-4 lg:flex-row">
        <div v-if="current.media" class="flex w-full shrink-0 flex-col gap-3 lg:w-80">
          <Card class="overflow-hidden bg-black">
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
          </Card>

          <Card v-if="current.speakers.length > 0" class="p-3">
            <h3 class="mb-2 text-xs font-semibold text-muted-foreground">说话人标签</h3>
            <div class="space-y-2">
              <div v-for="sp in current.speakers" :key="sp.id" class="flex items-center gap-2">
                <span class="size-3 shrink-0 rounded-full" :style="{ backgroundColor: sp.color }" />
                <Input
                  :model-value="sp.name"
                  class="h-7 text-xs"
                  @update:model-value="sp.name = $event; dirty = true"
                />
              </div>
            </div>
          </Card>
        </div>

        <!-- Segments Editor -->
        <Card class="flex min-h-0 flex-1 flex-col overflow-hidden">
          <div class="flex items-center justify-between border-b border-border px-4 py-2.5 text-xs">
            <span class="font-medium text-muted-foreground">字幕列表（点击时间轴跳转播放，支持原文/译文行内编辑）</span>
            <Button variant="outline" size="xs" @click="addCue">
              <Plus class="size-3" />
              <span>新增一条</span>
            </Button>
          </div>

          <div class="flex-1 divide-y divide-border overflow-y-auto">
            <div v-if="current.segments.length === 0" class="p-10 text-center text-xs text-muted-foreground">
              尚未生成字幕，请在上方选择本地 ONNX 或云端引擎后点击「开始转写」
            </div>

            <div
              v-for="(seg, idx) in current.segments"
              :key="seg.id"
              class="space-y-2 p-3 transition"
              :class="activeSegmentId === seg.id ? 'bg-accent/60' : ''"
            >
              <div class="flex flex-wrap items-center gap-2 text-[11px]">
                <Button variant="secondary" size="xs" class="h-6 px-2 font-mono text-[11px]" @click="seekTo(seg.start_ms)">
                  #{{ idx + 1 }} ▶
                </Button>
                <Input
                  :model-value="formatTimeMs(seg.start_ms)"
                  class="h-7 w-24 px-2 font-mono text-[11px]"
                  @change="updateCueTime(seg, 'start_ms', ($event.target as HTMLInputElement).value)"
                />
                <span class="text-muted-foreground">→</span>
                <Input
                  :model-value="formatTimeMs(seg.end_ms)"
                  class="h-7 w-24 px-2 font-mono text-[11px]"
                  @change="updateCueTime(seg, 'end_ms', ($event.target as HTMLInputElement).value)"
                />
                <Select
                  v-if="current.speakers.length > 0"
                  :model-value="seg.speaker_id ?? '__none__'"
                  @update:model-value="setSpeaker(seg, $event)"
                >
                  <SelectTrigger size="sm" class="h-7 w-32 text-[11px]">
                    <SelectValue placeholder="说话人" />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="__none__">无说话人</SelectItem>
                    <SelectItem v-for="sp in current.speakers" :key="sp.id" :value="sp.id">
                      {{ sp.name }}
                    </SelectItem>
                  </SelectContent>
                </Select>
                <Button
                  variant="ghost"
                  size="icon-xs"
                  class="ml-auto size-6"
                  @click="removeCue(idx)"
                >
                  <Trash2 class="size-3.5 text-destructive" />
                </Button>
              </div>

              <div class="grid gap-2 md:grid-cols-2">
                <Textarea
                  :model-value="seg.text"
                  rows="2"
                  placeholder="原文..."
                  class="min-h-14 text-xs"
                  @update:model-value="seg.text = $event; dirty = true"
                />
                <Textarea
                  :model-value="seg.translation ?? ''"
                  rows="2"
                  placeholder="译文（可手动填写或从翻译工作台同步）..."
                  class="min-h-14 text-xs"
                  @update:model-value="seg.translation = $event || null; dirty = true"
                />
              </div>
            </div>
          </div>
        </Card>
      </div>
    </section>

    <section v-else class="flex flex-1 flex-col items-center justify-center gap-3 text-muted-foreground">
      <Captions class="size-10 opacity-40" />
      <p class="text-sm">上传音视频或字幕文件开始处理</p>
    </section>

    <!-- Send to Translate Dialog -->
    <Dialog
      v-model:open="showSendDialog"
      title="发送字幕到翻译工作台"
      description="保留时间轴与说话人标签，创建一个可并发 LLM 翻译的字幕工程"
    >
      <div class="space-y-4">
        <div class="space-y-1.5">
          <Label>目标语言</Label>
          <Select v-model="sendTargetLang">
            <SelectTrigger>
              <SelectValue placeholder="选择目标语言" />
            </SelectTrigger>
            <SelectContent>
              <SelectItem v-for="l in store.languages" :key="l.code" :value="l.code">
                {{ l.name }}
              </SelectItem>
            </SelectContent>
          </Select>
        </div>

        <div class="space-y-1.5">
          <Label>LLM Provider</Label>
          <Select v-model="sendProvider">
            <SelectTrigger>
              <SelectValue placeholder="选择 LLM Provider" />
            </SelectTrigger>
            <SelectContent>
              <SelectItem v-for="name in llmProviderNames" :key="name" :value="name">
                {{ name }}
              </SelectItem>
            </SelectContent>
          </Select>
        </div>
      </div>

      <div class="flex justify-end gap-2 pt-2">
        <Button variant="outline" size="sm" @click="showSendDialog = false">取消</Button>
        <Button size="sm" @click="sendToTranslate">创建并跳转翻译</Button>
      </div>
    </Dialog>
  </div>
</template>
