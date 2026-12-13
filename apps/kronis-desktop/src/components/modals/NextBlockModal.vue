<template>
  <div class="modal-backdrop" @click.self="$emit('close')">
    <div class="modal-box">
      <h2 class="modal-title">Switch Contiguous Block</h2>
      <form @submit.prevent="submit">
        <div class="form-group">
          <label for="nb-type">Activity Type</label>
          <custom-dropdown
            id="nb-type"
            v-model="activityType"
            :options="activityOptions"
          />
        </div>

        <div class="form-group">
          <label for="nb-title">Block Title</label>
          <input
            id="nb-title"
            type="text"
            v-model="title"
            placeholder="Optional description (defaults to activity label)"
          />
        </div>

        <div class="modal-actions">
          <button type="button" class="btn" @click="$emit('close')">Cancel</button>
          <button type="submit" class="btn btn-primary" :disabled="!activityType">
            Switch Now
          </button>
        </div>
      </form>
    </div>
  </div>
</template>

<script lang="ts">
import { defineComponent, PropType } from 'vue';
import CustomDropdown, { DropdownOption } from '../inputs/CustomDropdown.vue';
import { ActivityTypeDto } from '../../types';

export default defineComponent({
  name: 'NextBlockModal',
  components: { CustomDropdown },
  props: {
    activityTypes: {
      type: Array as PropType<ActivityTypeDto[]>,
      required: true,
    },
    initialActivityType: {
      type: String,
      default: '',
    },
  },
  emits: ['close', 'done'],
  data() {
    return {
      activityType:
        this.initialActivityType ||
        (this.activityTypes.length > 0 ? this.activityTypes[0].name : ''),
      title: '',
    };
  },
  computed: {
    activityOptions(): DropdownOption[] {
      return this.activityTypes.map((t) => ({
        value: t.name,
        label: t.label,
        color: t.color_hex,
        meta: t.name,
      }));
    },
  },
  methods: {
    submit() {
      if (!this.activityType) return;
      this.$emit('done', {
        activityType: this.activityType,
        title: this.title.trim(),
      });
    },
  },
});
</script>
