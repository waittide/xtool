<script setup lang="ts">
import {
  Boxes,
  Captions,
  Home,
  Languages,
  Lock,
  PanelLeftClose,
  PanelLeftOpen,
  Settings,
  Wrench,
} from 'lucide-vue-next'
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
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

const collapsed = computed(() => !!store.preferences.sidebar_collapsed)

const navItems = computed(() => [
  { name: 'home', path: '/', label: t('nav.home'), icon: Home },
  { name: 'translate', path: '/translate', label: t('nav.translate'), icon: Languages },
  { name: 'subtitle', path: '/subtitle', label: t('nav.subtitle'), icon: Captions },
  { name: 'models', path: '/models', label: t('nav.models'), icon: Boxes },
  { name: 'settings', path: '/settings', label: t('nav.settings'), icon: Settings },
])

function toggleSidebar() {
  void store.savePreferences({ sidebar_collapsed: !collapsed.value })
}

function onKeyDown(e: KeyboardEvent) {
  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'b') {
    const tag = (e.target as HTMLElement | null)?.tagName
    if (tag === 'INPUT' || tag === 'TEXTAREA') return
    e.preventDefault()
    toggleSidebar()
  }
}

onMounted(async () => {
  window.addEventListener('keydown', onKeyDown)
  await store.init()
  if (store.authenticated && route.path === '/' && store.preferences.last_tool) {
    const target = store.preferences.last_tool
    if (['translate', 'subtitle', 'models', 'settings'].includes(target)) {
      await router.replace(`/${target}`)
    }
  }
})

onUnmounted(() => {
  window.removeEventListener('keydown', onKeyDown)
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
    loginError.value = err instanceof Error ? err.message : t('common.loginFailed')
  } finally {
    loggingIn.value = false
  }
}
</script>

<template>
  <div class="flex h-screen w-screen overflow-hidden bg-background text-foreground">
    <div v-if="!store.ready" class="flex flex-1 items-center justify-center">
      <div class="flex items-center gap-2 text-muted-foreground">
        <Wrench class="size-4 animate-spin text-foreground" />
        <span class="text-sm">{{ t('common.loading') }}</span>
      </div>
    </div>

    <div v-else-if="!store.authenticated" class="flex flex-1 items-center justify-center p-6">
      <Card class="w-full max-w-sm p-6 shadow-lg">
        <div class="mb-5 flex items-center gap-3">
          <div class="flex size-9 items-center justify-center rounded-lg bg-primary text-primary-foreground">
            <Lock class="size-4" />
          </div>
          <h1 class="text-base font-semibold tracking-tight">{{ t('common.loginTitle') }}</h1>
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

    <template v-else>
      <aside
        class="flex shrink-0 flex-col border-r border-sidebar-border bg-sidebar text-sidebar-foreground transition-[width] duration-200"
        :class="collapsed ? 'w-14' : 'w-48'"
      >
        <div
          class="flex items-center py-3"
          :class="collapsed ? 'justify-center px-2' : 'justify-between px-3.5'"
        >
          <div v-if="!collapsed" class="flex min-w-0 items-center gap-2">
            <div class="flex size-7 shrink-0 items-center justify-center rounded-md bg-primary text-primary-foreground">
              <Wrench class="size-3.5" />
            </div>
            <span class="truncate font-semibold tracking-tight text-foreground">{{ t('app.title') }}</span>
            <Badge variant="secondary" class="px-1.5 py-0 text-[10px]">
              {{ store.isDesktop ? t('app.desktop') : t('app.web') }}
            </Badge>
          </div>
          <Button
            variant="ghost"
            size="icon-xs"
            class="shrink-0 text-muted-foreground hover:text-foreground"
            :title="collapsed ? t('app.expandSidebar') : t('app.collapseSidebar')"
            @click="toggleSidebar"
          >
            <PanelLeftOpen v-if="collapsed" class="size-4" />
            <PanelLeftClose v-else class="size-4" />
          </Button>
        </div>

        <Separator />

        <nav class="flex-1 space-y-1 p-2">
          <Button
            v-for="item in navItems"
            :key="item.name"
            :to="item.path"
            :variant="route.name === item.name ? 'secondary' : 'ghost'"
            size="sm"
            :title="collapsed ? item.label : undefined"
            class="w-full font-medium"
            :class="[
              collapsed ? 'justify-center px-0' : 'justify-start gap-2.5 px-3',
              route.name === item.name ? 'text-foreground' : 'text-muted-foreground',
            ]"
          >
            <component :is="item.icon" class="size-4 shrink-0" />
            <span v-if="!collapsed" class="truncate">{{ item.label }}</span>
          </Button>
        </nav>

        <div
          v-if="!collapsed"
          class="px-3 py-2.5 text-center font-mono text-[10px] text-muted-foreground/70"
        >
          v{{ store.info?.version }}
        </div>
      </aside>

      <main class="relative flex min-w-0 flex-1 flex-col overflow-hidden bg-background">
        <div
          v-if="!store.sseConnected"
          class="border-b border-warning/30 bg-warning/10 px-4 py-1.5 text-center text-xs font-medium text-warning"
        >
          {{ t('app.reconnecting') }}
        </div>
        <RouterView />
      </main>
    </template>

    <div
      v-if="store.toastMessage"
      class="fixed right-5 bottom-5 z-50 rounded-lg border border-border px-4 py-2.5 text-xs font-medium shadow-lg"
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
