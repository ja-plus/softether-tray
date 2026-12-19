<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'

const props = defineProps<{ since: number }>()

const now = ref(Date.now())
let timer: number | undefined

const text = computed(() => {
  const totalSeconds = Math.max(0, Math.floor(now.value / 1000 - props.since))
  const hours = Math.floor(totalSeconds / 3600)
  const minutes = Math.floor((totalSeconds % 3600) / 60)
  const seconds = totalSeconds % 60
  return [hours, minutes, seconds].map((value) => String(value).padStart(2, '0')).join(':')
})

function stop() {
  window.clearInterval(timer)
  timer = undefined
}

function start() {
  stop()
  // 藏到托盘/最小化时没人看时长，计时器停掉，别每秒白醒一次
  if (document.hidden) return
  now.value = Date.now()
  timer = window.setInterval(() => {
    now.value = Date.now()
  }, 1000)
}

function onVisibilityChange() {
  if (document.hidden) stop()
  else start()
}

onMounted(() => {
  start()
  document.addEventListener('visibilitychange', onVisibilityChange)
})

watch(() => props.since, start)

onBeforeUnmount(() => {
  stop()
  document.removeEventListener('visibilitychange', onVisibilityChange)
})
</script>

<template>
  <span class="action-duration">{{ text }}</span>
</template>
