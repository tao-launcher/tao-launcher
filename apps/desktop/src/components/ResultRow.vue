<script setup lang="ts">
import { computed, ref, watch } from "vue";
import {
  KIND_ICONS,
  KIND_LABELS,
  getFileExtension,
  splitHighlight,
  type SearchResult,
} from "../types";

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

const iconFailed = ref(false);

watch(
  () => props.item.icon,
  () => {
    iconFailed.value = false;
  },
);

const fileExt = computed(() => getFileExtension(props.item));
const titleSegments = computed(() =>
  splitHighlight(props.item.title, props.query),
);
const subtitleSegments = computed(() =>
  splitHighlight(props.item.subtitle, props.query),
);
</script>

<template>
  <button
    :id="`result-${index}`"
    class="row"
    :class="{ selected }"
    type="button"
    role="option"
    tabindex="-1"
    :aria-selected="selected"
    @mousemove="emit('hover', index, $event)"
    @mouseleave="emit('leave')"
    @click="emit('activate', index)"
  >
    <img
      v-if="item.icon && !iconFailed"
      class="row-icon"
      :src="item.icon"
      alt=""
      aria-hidden="true"
      @error="iconFailed = true"
    />
    <span
      v-else-if="fileExt"
      class="glyph-tile file-type-icon"
      :class="{ 'is-long': fileExt.length > 3 }"
      aria-hidden="true"
    >
      {{ fileExt }}
    </span>
    <span v-else class="glyph-tile" aria-hidden="true">
      <svg class="ti stroke-icon">
        <use :href="`#i-${KIND_ICONS[item.kind]}`" />
      </svg>
    </span>

    <span class="row-main">
      <span class="title">
        <template v-for="(segment, segIdx) in titleSegments" :key="segIdx">
          <mark v-if="segment.matched">{{ segment.text }}</mark>
          <template v-else>{{ segment.text }}</template>
        </template>
      </span>
      <span v-if="item.subtitle" class="subtitle">
        <template v-for="(segment, segIdx) in subtitleSegments" :key="segIdx">
          <mark v-if="segment.matched">{{ segment.text }}</mark>
          <template v-else>{{ segment.text }}</template>
        </template>
      </span>
    </span>

    <span class="meta">
      <span class="type">{{ KIND_LABELS[item.kind] }}</span>
      <span v-if="selected" class="hint">{{ item.hint }}</span>
    </span>
  </button>
</template>
