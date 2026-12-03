<script setup lang="ts">
import { ArrowRight, Boxes, Captions, Languages } from 'lucide-vue-next'
import { onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { Badge, Card } from '@/components/ui'
import { api } from '@/lib/api'
import { useSystemStore } from '@/stores/system'

const store = useSystemStore()
const { t } = useI18n()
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
    // ignore
  }
})
</script>

<template>
  <div class="flex-1 overflow-y-auto p-8">
    <div class="mx-auto max-w-4xl space-y-6">
      <h1 class="text-xl font-semibold tracking-tight">{{ t('nav.home') }}</h1>

      <section class="grid gap-4 md:grid-cols-3">
        <RouterLink to="/translate" class="group block">
          <Card class="flex h-full flex-col justify-between p-5 transition hover:border-foreground/30">
            <div class="flex items-center justify-between">
              <div class="flex size-9 items-center justify-center rounded-lg bg-secondary">
                <Languages class="size-4" />
              </div>
              <Badge variant="outline">{{ translateCount }}</Badge>
            </div>
            <div class="mt-4 flex items-center justify-between">
              <span class="text-sm font-medium">{{ t('nav.translate') }}</span>
              <ArrowRight class="size-4 text-muted-foreground transition group-hover:translate-x-0.5" />
            </div>
          </Card>
        </RouterLink>

        <RouterLink to="/subtitle" class="group block">
          <Card class="flex h-full flex-col justify-between p-5 transition hover:border-foreground/30">
            <div class="flex items-center justify-between">
              <div class="flex size-9 items-center justify-center rounded-lg bg-secondary">
                <Captions class="size-4" />
              </div>
              <Badge variant="outline">{{ subtitleCount }}</Badge>
            </div>
            <div class="mt-4 flex items-center justify-between">
              <span class="text-sm font-medium">{{ t('nav.subtitle') }}</span>
              <ArrowRight class="size-4 text-muted-foreground transition group-hover:translate-x-0.5" />
            </div>
          </Card>
        </RouterLink>

        <RouterLink to="/models" class="group block">
          <Card class="flex h-full flex-col justify-between p-5 transition hover:border-foreground/30">
            <div class="flex items-center justify-between">
              <div class="flex size-9 items-center justify-center rounded-lg bg-secondary">
                <Boxes class="size-4" />
              </div>
              <Badge variant="outline">
                {{ Object.keys(store.llmProviders).length + Object.keys(store.asrProviders).length }}
              </Badge>
            </div>
            <div class="mt-4 flex items-center justify-between">
              <span class="text-sm font-medium">{{ t('nav.models') }}</span>
              <ArrowRight class="size-4 text-muted-foreground transition group-hover:translate-x-0.5" />
            </div>
          </Card>
        </RouterLink>
      </section>
    </div>
  </div>
</template>
