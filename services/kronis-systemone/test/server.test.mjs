import test from 'node:test';
import assert from 'node:assert/strict';
import { buildLayaInputs, selectDistinctChoices, toKronisResponse } from '../src/decision.mjs';

test('selectDistinctChoices deduplicates, removes rejected labels, and caps at 15', () => {
  const many = Array.from({ length: 40 }, (_, i) => ({
    label: `task_${i}`,
    context_group: 'misc',
  }));
  const picked = selectDistinctChoices({
    state: {
      active_block: 'task_2',
      recent_rejections: ['task_0', 'coding'],
      pattern_priors: [
        { label: 'study.pathology', prior_score: 0.85, support_count: 5 },
        { label: 'coding', prior_score: 0.7, support_count: 3 },
      ],
    },
    choices: [{ label: 'coding', context_group: 'dev' }, { label: 'CODING' }, ...many],
  });

  assert.ok(picked.length <= 15);
  assert.ok(!picked.some((p) => p.label.toLowerCase() === 'coding'));
  assert.ok(!picked.some((p) => p.label.toLowerCase() === 'task_0'));
  assert.equal(picked[0].label, 'study.pathology');
  assert.equal(picked[1].label, 'task_2');
});

test('buildLayaInputs and toKronisResponse map SystemOne probabilities cleanly', () => {
  const prepared = buildLayaInputs({
    state: {
      cluster_id: 'cluster-phys-0001',
      motion_pattern: 'fine_manual_work',
      location_zone: 'cytology_lab',
      active_app: null,
      active_app_group: 'none',
      circadian_band: 'afternoon',
      digital_absent: true,
      hr_mean: 72.4,
      steps_count: 0,
      active_block: 'coding',
      pattern_priors: [{ label: 'clinical.microscopy', prior_score: 0.88, support_count: 6 }],
      recent_rejections: [],
    },
    choices: [
      { label: 'clinical.microscopy', context_group: 'clinical' },
      { label: 'coding', context_group: 'dev' },
    ],
  });

  assert.ok(prepared);
  assert.equal(prepared.compactState.app, 'screen_off_or_absent');
  assert.equal(prepared.questions.activity.type, 'choice');
  assert.equal(prepared.questions.switch_warranted.type, 'noul');

  const mapped = toKronisResponse({
    model: 'laya-onnx',
    usage: { input_tokens: 142, output_tokens: 2 },
    answers: {
      activity: {
        type: 'choice',
        choice: 'clinical.microscopy',
        probabilities: { 'clinical.microscopy': 0.93, coding: 0.07 },
        answer_confidence: 0.93,
      },
      switch_warranted: {
        type: 'noul',
        noul: 0.91,
        answer_confidence: 0.91,
      },
    },
  });

  assert.equal(mapped.choice, 'clinical.microscopy');
  assert.equal(mapped.confidence, 0.93);
  assert.equal(mapped.scores[0].label, 'clinical.microscopy');
  assert.ok(mapped.evidence.includes('laya:p=0.93'));
});
