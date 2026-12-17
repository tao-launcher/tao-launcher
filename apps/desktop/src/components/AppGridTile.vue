<script setup lang="ts">
import { computed } from "vue";
import { splitHighlight, type SearchResult } from "../types";

const props = defineProps<{
  item: SearchResult;
  index: number;
  selected: boolean;
  query: string;
}>();

const emit = defineEmits<{
  hover: [index: number, event: MouseEvent];
  leave: [];
  activate: [index: number];
}>();

const titleSegments = computed(() =>
  splitHighlight(props.item.title, props.query),
);
</script>

<template>
  <button
    :id="`result-${index}`"
    class="app-tile"
    :class="{ selected }"
    type="button"
    role="option"
    tabindex="-1"
    :aria-selected="selected"
    @mousemove="emit('hover', index, $event)"
    @mouseleave="emit('leave')"
    @click="emit('activate', index)"
  >
    <img v-if="item.icon" class="app-grid-icon" :src="item.icon" alt="" />
    <span v-else class="app-grid-fallback" aria-hidden="true">
      <svg class="stroke-icon">
        <use href="#i-app" />
      </svg>
    </span>

    <span class="app-label">
      <template v-for="(segment, segIdx) in titleSegments" :key="segIdx">
        <mark v-if="segment.matched">{{ segment.text }}</mark>
        <template v-else>{{ segment.text }}</template>
      </template>
    </span>
  </button>
</template>
