<script setup lang="ts">
import { ArrowRight, Captions, Cpu, Languages, Settings, Sparkles } from 'lucide-vue-next'
import { onMounted, ref } from 'vue'
import { api } from '@/lib/api'
import { useSystemStore } from '@/stores/system'

const store = useSystemStore()
const translateCount = ref(0)
const subtitleCount = ref(0)

onMounted(async () => {
  try {
    const [tr, sub] = await Promise.all([
      api.listTranslateProjects(),
      api.listSubtitleProjects(),
    ])
    translateCount.value = tr.length
    subtitleCount.value = sub.length
  } catch {
    // ignore on dashboard load
  }
})
</script>

<template>
  <div class="flex-1 overflow-y-auto p-8">
    <div class="mx-auto max-w-5xl space-y-8">
      <header class="space-y-2">
        <div class="inline-flex items-center gap-2 rounded-full bg-indigo-50 px-3 py-1 text-xs font-medium text-indigo-700 dark:bg-indigo-950 dark:text-indigo-300">
          <Sparkles class="h-3.5 w-3.5" />
          <span>Web &amp; Desktop 统一工具箱</span>
        </div>
        <h1 class="text-2xl font-bold tracking-tight">欢迎使用 XTool</h1>
        <p class="text-sm text-slate-500 dark:text-slate-400">
          集成并发 LLM 文本/字幕翻译与本地/云端 AI 语音转字幕工作台，支持音视频转写 → 一键翻译 → 多格式（SRT / VTT / ASS / TXT）双语导出。
        </p>
      </header>

      <section class="grid gap-5 md:grid-cols-2">
        <RouterLink
          to="/translate"
          class="group flex flex-col justify-between rounded-2xl border border-slate-200 bg-white p-6 shadow-xs transition hover:border-indigo-400 hover:shadow-md dark:border-slate-800 dark:bg-slate-900"
        >
          <div class="space-y-3">
            <div class="flex items-center justify-between">
              <div class="flex h-11 w-11 items-center justify-center rounded-xl bg-indigo-50 text-indigo-600 dark:bg-indigo-950 dark:text-indigo-300">
                <Languages class="h-6 w-6" />
              </div>
              <span class="rounded-full bg-slate-100 px-2.5 py-1 text-xs font-medium text-slate-600 dark:bg-slate-800 dark:text-slate-300">
                {{ translateCount }} 个工程
              </span>
            </div>
            <h2 class="text-lg font-semibold">翻译工作台</h2>
            <p class="text-sm leading-relaxed text-slate-500 dark:text-slate-400">
              支持 Anthropic Messages、OpenAI Responses / Chat Completions；支持 TXT 文档与 SRT / VTT / ASS 字幕并发翻译、失败重试、人工校对与四模式导出。
            </p>
          </div>
          <div class="mt-5 flex items-center gap-1 text-sm font-medium text-indigo-600 group-hover:translate-x-0.5 dark:text-indigo-400">
            <span>打开翻译工作台</span>
            <ArrowRight class="h-4 w-4" />
          </div>
        </RouterLink>

        <RouterLink
          to="/subtitle"
          class="group flex flex-col justify-between rounded-2xl border border-slate-200 bg-white p-6 shadow-xs transition hover:border-emerald-400 hover:shadow-md dark:border-slate-800 dark:bg-slate-900"
        >
          <div class="space-y-3">
            <div class="flex items-center justify-between">
              <div class="flex h-11 w-11 items-center justify-center rounded-xl bg-emerald-50 text-emerald-600 dark:bg-emerald-950 dark:text-emerald-300">
                <Captions class="h-6 w-6" />
              </div>
              <span class="rounded-full bg-slate-100 px-2.5 py-1 text-xs font-medium text-slate-600 dark:bg-slate-800 dark:text-slate-300">
                {{ subtitleCount }} 个项目
              </span>
            </div>
            <h2 class="text-lg font-semibold">字幕与语音转写</h2>
            <p class="text-sm leading-relaxed text-slate-500 dark:text-slate-400">
              音视频上传与内置播放器同步校对；支持云端 OpenAI 兼容 ASR 与本地 Whisper / Parakeet / SenseVoice / 说话人分离，支持一键发送到翻译并回填双语导出。
            </p>
          </div>
          <div class="mt-5 flex items-center gap-1 text-sm font-medium text-emerald-600 group-hover:translate-x-0.5 dark:text-emerald-400">
            <span>打开字幕工作台</span>
            <ArrowRight class="h-4 w-4" />
          </div>
        </RouterLink>
      </section>

      <section class="grid gap-4 md:grid-cols-3">
        <div class="rounded-xl border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900">
          <div class="flex items-center gap-2 text-xs font-medium text-slate-500">
            <Settings class="h-4 w-4 text-indigo-500" />
            <span>已配置 LLM Provider</span>
          </div>
          <p class="mt-2 text-2xl font-bold">{{ Object.keys(store.llmProviders).length }}</p>
        </div>

        <div class="rounded-xl border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900">
          <div class="flex items-center gap-2 text-xs font-medium text-slate-500">
            <Captions class="h-4 w-4 text-emerald-500" />
            <span>已配置云端 ASR Provider</span>
          </div>
          <p class="mt-2 text-2xl font-bold">{{ Object.keys(store.asrProviders).length }}</p>
        </div>

        <div class="rounded-xl border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900">
          <div class="flex items-center gap-2 text-xs font-medium text-slate-500">
            <Cpu class="h-4 w-4 text-amber-500" />
            <span>本地离线 ASR 引擎</span>
          </div>
          <p class="mt-2 text-sm font-semibold">
            <span v-if="store.localAsrEnabled" class="text-emerald-600 dark:text-emerald-400">已启用 (Whisper / ONNX / Diarize)</span>
            <span v-else class="text-amber-600 dark:text-amber-400">精简 Web 模式（云端 ASR 可用）</span>
          </p>
        </div>
      </section>
    </div>
  </div>
</template>
