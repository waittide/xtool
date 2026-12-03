<script setup lang="ts">
import {
  Captions,
  Globe,
  Home,
  Languages,
  Lock,
  Monitor,
  Moon,
  Settings,
  Sun,
  Wrench,
} from 'lucide-vue-next'
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { Badge, Button, Card, Input, Separator } from '@/components/ui'
import { useSystemStore } from '@/stores/system'

const store = useSystemStore()
const route = useRoute()
const router = useRouter()
const { t } = useI18n()

const passwordInput = ref('')
const loginError = ref('')
const loggingIn = ref(false)

const navItems = computed(() => [
  { name: 'home', path: '/', label: t('nav.home'), icon: Home },
  { name: 'translate', path: '/translate', label: t('nav.translate'), icon: Languages },
  { name: 'subtitle', path: '/subtitle', label: t('nav.subtitle'), icon: Captions },
  { name: 'settings', path: '/settings', label: t('nav.settings'), icon: Settings },
])

onMounted(async () => {
  await store.init()
  if (store.authenticated && route.path === '/' && store.preferences.last_tool) {
    const target = store.preferences.last_tool
    if (['translate', 'subtitle', 'settings'].includes(target)) {
      await router.replace(`/${target}`)
    }
  }
})

watch(
  () => route.name,
  (name) => {
    if (!store.ready || !store.authenticated || typeof name !== 'string') return
    if (name !== store.preferences.last_tool) {
      void store.savePreferences({ last_tool: name })
    }
  },
)

async function submitLogin() {
  loginError.value = ''
  loggingIn.value = true
  try {
    await store.login(passwordInput.value)
    passwordInput.value = ''
  } catch (err) {
    loginError.value = err instanceof Error ? err.message : '登录失败'
  } finally {
    loggingIn.value = false
  }
}

function cycleTheme() {
  const order: Array<'system' | 'light' | 'dark'> = ['system', 'light', 'dark']
  const idx = order.indexOf(store.preferences.theme)
  const next = order[(idx + 1) % order.length]
  void store.savePreferences({ theme: next })
}

function toggleLocale() {
  const next = store.preferences.locale === 'zh-CN' ? 'en' : 'zh-CN'
  void store.savePreferences({ locale: next })
}
</script>

<template>
  <div class="flex h-screen w-screen overflow-hidden bg-background text-foreground">
    <!-- Loading Screen -->
    <div v-if="!store.ready" class="flex flex-1 items-center justify-center">
      <div class="flex items-center gap-2.5 text-muted-foreground">
        <Wrench class="size-4 animate-spin text-foreground" />
        <span class="text-sm font-medium">{{ t('common.loading') }}</span>
      </div>
    </div>

    <!-- Web Password Gate -->
    <div v-else-if="!store.authenticated" class="flex flex-1 items-center justify-center p-6">
      <Card class="w-full max-w-sm p-6 shadow-lg">
        <div class="mb-5 flex items-center gap-3">
          <div class="flex size-10 items-center justify-center rounded-lg bg-primary text-primary-foreground">
            <Lock class="size-5" />
          </div>
          <div>
            <h1 class="text-base font-semibold tracking-tight">{{ t('common.loginTitle') }}</h1>
            <p class="text-xs text-muted-foreground">XTool {{ store.info?.version }}</p>
          </div>
        </div>
        <form class="space-y-4" @submit.prevent="submitLogin">
          <Input
            v-model="passwordInput"
            type="password"
            autofocus
            :placeholder="t('common.loginPlaceholder')"
          />
          <p v-if="loginError" class="text-xs text-destructive">{{ loginError }}</p>
          <Button type="submit" class="w-full" :loading="loggingIn" :disabled="!passwordInput">
            {{ t('common.loginBtn') }}
          </Button>
        </form>
      </Card>
    </div>

    <!-- Main Toolbox Shell -->
    <template v-else>
      <aside class="flex w-56 shrink-0 flex-col border-r border-sidebar-border bg-sidebar text-sidebar-foreground">
        <div class="flex items-center gap-2.5 px-4 py-3.5">
          <div class="flex size-8 items-center justify-center rounded-lg bg-primary text-primary-foreground shadow-xs">
            <Wrench class="size-4" />
          </div>
          <div class="min-w-0">
            <div class="flex items-center gap-1.5">
              <span class="font-semibold tracking-tight text-foreground">{{ t('app.title') }}</span>
              <Badge variant="secondary" class="px-1.5 py-0 text-[10px]">
                {{ store.isDesktop ? t('app.desktop') : t('app.web') }}
              </Badge>
            </div>
            <p class="truncate text-[11px] text-muted-foreground">{{ t('app.subtitle') }}</p>
          </div>
        </div>

        <Separator />

        <nav class="flex-1 space-y-1 p-2.5">
          <Button
            v-for="item in navItems"
            :key="item.name"
            :to="item.path"
            :variant="route.name === item.name ? 'secondary' : 'ghost'"
            size="sm"
            class="w-full justify-start gap-2.5 px-3 font-medium"
            :class="route.name === item.name ? 'text-foreground' : 'text-muted-foreground'"
          >
            <component :is="item.icon" class="size-4 shrink-0" />
            <span class="truncate">{{ item.label }}</span>
          </Button>
        </nav>

        <Separator />

        <div class="p-3">
          <div class="flex items-center gap-1.5">
            <Button variant="outline" size="xs" class="flex-1" @click="cycleTheme">
              <Sun v-if="store.preferences.theme === 'light'" class="size-3.5" />
              <Moon v-else-if="store.preferences.theme === 'dark'" class="size-3.5" />
              <Monitor v-else class="size-3.5" />
              <span class="capitalize">{{ store.preferences.theme }}</span>
            </Button>
            <Button variant="outline" size="xs" @click="toggleLocale">
              <Globe class="size-3.5" />
              <span>{{ store.preferences.locale === 'zh-CN' ? '中' : 'EN' }}</span>
            </Button>
          </div>
          <p class="mt-2 truncate text-center font-mono text-[10px] text-muted-foreground">
            {{ store.info?.build_id }}
          </p>
        </div>
      </aside>

      <main class="relative flex min-w-0 flex-1 flex-col overflow-hidden bg-background">
        <RouterView />
      </main>
    </template>

    <!-- Toast Notification -->
    <div
      v-if="store.toastMessage"
      class="fixed right-5 bottom-5 z-50 rounded-lg border border-border px-4 py-2.5 text-xs font-medium shadow-lg transition-all"
      :class="{
        'bg-popover text-popover-foreground': store.toastMessage.tone === 'info',
        'bg-success text-success-foreground border-transparent': store.toastMessage.tone === 'success',
        'bg-destructive text-destructive-foreground border-transparent': store.toastMessage.tone === 'error',
      }"
    >
      {{ store.toastMessage.text }}
    </div>
  </div>
</template>
