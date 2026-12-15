<template>
  <svg
    v-if="safeCustomPath"
    :width="size"
    :height="size"
    viewBox="0 0 24 24"
    fill="currentColor"
    class="act-mdi-icon"
    aria-hidden="true"
  >
    <path :d="safeCustomPath" />
  </svg>
  <component v-else :is="resolvedComponent" :size="size" class="act-mdi-icon" />
</template>

<script lang="ts">
import { defineComponent, type Component } from 'vue';
import AccountGroupIcon from 'vue-material-design-icons/AccountGroup.vue';
import BookOpenPageVariantIcon from 'vue-material-design-icons/BookOpenPageVariant.vue';
import BookOpenVariantIcon from 'vue-material-design-icons/BookOpenVariant.vue';
import BrainIcon from 'vue-material-design-icons/Brain.vue';
import BriefcaseIcon from 'vue-material-design-icons/Briefcase.vue';
import CarIcon from 'vue-material-design-icons/Car.vue';
import ClipboardCheckOutlineIcon from 'vue-material-design-icons/ClipboardCheckOutline.vue';
import CodeTagsIcon from 'vue-material-design-icons/CodeTags.vue';
import CoffeeIcon from 'vue-material-design-icons/Coffee.vue';
import DumbbellIcon from 'vue-material-design-icons/Dumbbell.vue';
import EmailOutlineIcon from 'vue-material-design-icons/EmailOutline.vue';
import FileDocumentOutlineIcon from 'vue-material-design-icons/FileDocumentOutline.vue';
import FlaskIcon from 'vue-material-design-icons/Flask.vue';
import FoodAppleIcon from 'vue-material-design-icons/FoodApple.vue';
import GamepadVariantIcon from 'vue-material-design-icons/GamepadVariant.vue';
import HammerWrenchIcon from 'vue-material-design-icons/HammerWrench.vue';
import HeadphonesIcon from 'vue-material-design-icons/Headphones.vue';
import HeartPulseIcon from 'vue-material-design-icons/HeartPulse.vue';
import HospitalBuildingIcon from 'vue-material-design-icons/HospitalBuilding.vue';
import LaptopIcon from 'vue-material-design-icons/Laptop.vue';
import LightbulbOutlineIcon from 'vue-material-design-icons/LightbulbOutline.vue';
import MicroscopeIcon from 'vue-material-design-icons/Microscope.vue';
import MusicIcon from 'vue-material-design-icons/Music.vue';
import NotebookIcon from 'vue-material-design-icons/Notebook.vue';
import RunIcon from 'vue-material-design-icons/Run.vue';
import SchoolIcon from 'vue-material-design-icons/School.vue';
import SleepIcon from 'vue-material-design-icons/Sleep.vue';
import StethoscopeIcon from 'vue-material-design-icons/Stethoscope.vue';
import TagOutlineIcon from 'vue-material-design-icons/TagOutline.vue';
import VideoIcon from 'vue-material-design-icons/Video.vue';
import WalkIcon from 'vue-material-design-icons/Walk.vue';

export interface MaterialIconOption {
  id: string;
  label: string;
}

export const MATERIAL_ICON_OPTIONS: MaterialIconOption[] = [
  { id: 'tag-outline', label: 'Tag' },
  { id: 'stethoscope', label: 'Rounds' },
  { id: 'hospital-building', label: 'Hospital' },
  { id: 'microscope', label: 'Microscope' },
  { id: 'heart-pulse', label: 'Clinical / Vitals' },
  { id: 'flask', label: 'Pathology / Lab' },
  { id: 'clipboard-check-outline', label: 'Admin Check' },
  { id: 'file-document-outline', label: 'Notes / Docs' },
  { id: 'brain', label: 'Exam / Focus' },
  { id: 'notebook', label: 'Anki / Notes' },
  { id: 'book-open-variant', label: 'Physical Book' },
  { id: 'book-open-page-variant', label: 'PDF / Reading' },
  { id: 'school', label: 'Teaching / Study' },
  { id: 'lightbulb-outline', label: 'Recall / Ideas' },
  { id: 'video', label: 'Lecture Video' },
  { id: 'code-tags', label: 'Coding' },
  { id: 'laptop', label: 'Computer' },
  { id: 'email-outline', label: 'Email' },
  { id: 'account-group', label: 'Meeting' },
  { id: 'briefcase', label: 'Work / Office' },
  { id: 'hammer-wrench', label: 'Woodworking / Craft' },
  { id: 'dumbbell', label: 'Workout' },
  { id: 'run', label: 'Running' },
  { id: 'walk', label: 'Walking' },
  { id: 'food-apple', label: 'Meal' },
  { id: 'coffee', label: 'Rest / Coffee' },
  { id: 'car', label: 'Commute' },
  { id: 'sleep', label: 'Sleep' },
  { id: 'headphones', label: 'Audio' },
  { id: 'music', label: 'Music' },
  { id: 'gamepad-variant', label: 'Gaming' },
];

const ICON_COMPONENTS: Record<string, Component> = {
  'account-group': AccountGroupIcon,
  'book-open-page-variant': BookOpenPageVariantIcon,
  'book-open-variant': BookOpenVariantIcon,
  brain: BrainIcon,
  briefcase: BriefcaseIcon,
  car: CarIcon,
  'clipboard-check-outline': ClipboardCheckOutlineIcon,
  'code-tags': CodeTagsIcon,
  coffee: CoffeeIcon,
  dumbbell: DumbbellIcon,
  'email-outline': EmailOutlineIcon,
  'file-document-outline': FileDocumentOutlineIcon,
  flask: FlaskIcon,
  'food-apple': FoodAppleIcon,
  'gamepad-variant': GamepadVariantIcon,
  'hammer-wrench': HammerWrenchIcon,
  headphones: HeadphonesIcon,
  'heart-pulse': HeartPulseIcon,
  'hospital-building': HospitalBuildingIcon,
  laptop: LaptopIcon,
  'lightbulb-outline': LightbulbOutlineIcon,
  microscope: MicroscopeIcon,
  music: MusicIcon,
  notebook: NotebookIcon,
  run: RunIcon,
  school: SchoolIcon,
  sleep: SleepIcon,
  stethoscope: StethoscopeIcon,
  'tag-outline': TagOutlineIcon,
  video: VideoIcon,
  walk: WalkIcon,
};

export default defineComponent({
  name: 'ActivityIcon',
  props: {
    name: {
      type: String,
      default: 'tag-outline',
    },
    iconPath: {
      type: String,
      default: '',
    },
    size: {
      type: Number,
      default: 14,
    },
  },
  computed: {
    safeCustomPath(): string {
      const raw = (this.iconPath || '').trim();
      if (!raw || raw.length > 8192) {
        return '';
      }
      return /^[0-9a-zA-Z.,+\-\s]+$/.test(raw) ? raw : '';
    },
    resolvedComponent(): Component {
      const key = (this.name || 'tag-outline').trim().toLowerCase();
      return ICON_COMPONENTS[key] || TagOutlineIcon;
    },
  },
});
</script>

<style scoped>
.act-mdi-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  line-height: 1;
  flex-shrink: 0;
}
</style>
