<script setup lang="ts">
import { ArrowRight, Captions, Cpu, Languages, Settings, Sparkles } from 'lucide-vue-next'
import { onMounted, ref } from 'vue'
import { Badge, Card } from '@/components/ui'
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
        <Badge variant="secondary" class="gap-1.5 px-2.5 py-1">
          <Sparkles class="size-3" />
          <span>Web &amp; Desktop 统一纯 Rust 工具箱</span>
        </Badge>
        <h1 class="text-2xl font-bold tracking-tight">欢迎使用 XTool</h1>
        <p class="text-sm text-muted-foreground">
          集成并发 LLM 文本/字幕翻译与纯 Rust ONNX 离线 / 云端 AI 语音转字幕工作台，支持音视频转写 → 一键翻译 → 多格式（SRT / VTT / ASS / TXT）四模式双语导出。
        </p>
      </header>

      <section class="grid gap-5 md:grid-cols-2">
        <RouterLink to="/translate" class="group block">
          <Card class="flex h-full flex-col justify-between p-6 transition hover:border-foreground/30 hover:shadow-md">
            <div class="space-y-3">
              <div class="flex items-center justify-between">
                <div class="flex size-10 items-center justify-center rounded-lg bg-secondary text-foreground">
                  <Languages class="size-5" />
                </div>
                <Badge variant="outline">{{ translateCount }} 个工程</Badge>
              </div>
              <h2 class="text-base font-semibold tracking-tight">翻译工作台</h2>
              <p class="text-sm leading-relaxed text-muted-foreground">
                支持 Anthropic Messages、OpenAI Responses / Chat Completions；支持 TXT 文档与 SRT / VTT / ASS 字幕并发翻译、失败重试、人工校对与四模式导出。
              </p>
            </div>
            <div class="mt-5 flex items-center gap-1 text-sm font-medium text-foreground transition group-hover:translate-x-0.5">
              <span>打开翻译工作台</span>
              <ArrowRight class="size-4" />
            </div>
          </Card>
        </RouterLink>

        <RouterLink to="/subtitle" class="group block">
          <Card class="flex h-full flex-col justify-between p-6 transition hover:border-foreground/30 hover:shadow-md">
            <div class="space-y-3">
              <div class="flex items-center justify-between">
                <div class="flex size-10 items-center justify-center rounded-lg bg-secondary text-foreground">
                  <Captions class="size-5" />
                </div>
                <Badge variant="outline">{{ subtitleCount }} 个项目</Badge>
              </div>
              <h2 class="text-base font-semibold tracking-tight">字幕与语音转写</h2>
              <p class="text-sm leading-relaxed text-muted-foreground">
                音视频上传与内置播放器同步校对；内置纯 Rust ONNX 本地引擎（SenseVoice / Parakeet / Canary / Moonshine / OmniASR + 说话人分离）与云端 ASR，一键发送翻译并回填导出。
              </p>
            </div>
            <div class="mt-5 flex items-center gap-1 text-sm font-medium text-foreground transition group-hover:translate-x-0.5">
              <span>打开字幕工作台</span>
              <ArrowRight class="size-4" />
            </div>
          </Card>
        </RouterLink>
      </section>

      <section class="grid gap-4 md:grid-cols-3">
        <Card class="p-4">
          <div class="flex items-center gap-2 text-xs font-medium text-muted-foreground">
            <Settings class="size-4" />
            <span>已配置 LLM Provider</span>
          </div>
          <p class="mt-2 text-2xl font-bold">{{ Object.keys(store.llmProviders).length }}</p>
        </Card>

        <Card class="p-4">
          <div class="flex items-center gap-2 text-xs font-medium text-muted-foreground">
            <Captions class="size-4" />
            <span>已配置云端 ASR Provider</span>
          </div>
          <p class="mt-2 text-2xl font-bold">{{ Object.keys(store.asrProviders).length }}</p>
        </Card>

        <Card class="p-4">
          <div class="flex items-center gap-2 text-xs font-medium text-muted-foreground">
            <Cpu class="size-4" />
            <span>本地纯 Rust ASR 引擎</span>
          </div>
          <div class="mt-2.5">
            <Badge v-if="store.localAsrEnabled" variant="success">
              已启用 (ONNX 多引擎 + 说话人分离)
            </Badge>
            <Badge v-else variant="warning">精简 Web 模式（云端 ASR 可用）</Badge>
          </div>
        </Card>
      </section>
    </div>
  </div>
</template>
