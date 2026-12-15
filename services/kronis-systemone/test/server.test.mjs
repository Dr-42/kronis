import test from 'node:test';
import assert from 'node:assert/strict';
import { buildLayaInputs, selectDistinctChoices, toKronisResponse } from '../src/decision.mjs';

test('selectDistinctChoices removes active/rejected labels, prioritizes used/context options, and caps at 8', () => {
  const many = Array.from({ length: 40 }, (_, i) => ({
    label: `task_${i}`,
    context_group: 'misc',
    usage_count: i === 5 ? 4 : 0,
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
    choices: [
      { label: 'coding', context_group: 'dev' },
      { label: 'CODING' },
      { label: 'study.pathology', context_group: 'study' },
      ...many,
    ],
  });

  assert.ok(picked.length <= 8);
  assert.ok(!picked.some((p) => p.label.toLowerCase() === 'coding'));
  assert.ok(!picked.some((p) => p.label.toLowerCase() === 'task_0'));
  assert.ok(!picked.some((p) => p.label.toLowerCase() === 'task_2'));
  assert.equal(picked[0].label, 'study.pathology');
  assert.equal(picked[1].label, 'task_5');
});

test('buildLayaInputs builds clean observable state and maps stay vs switch responses', () => {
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
  assert.equal(typeof prepared.compactState, 'string');
  assert.ok(prepared.compactState.includes('cytology_lab'));
  assert.ok(!prepared.compactState.includes('coding'));
  assert.equal(prepared.questions.activity.type, 'choice');
  assert.ok('continue_current' in prepared.questions.activity.criteria);
  assert.equal(prepared.questions.switch_warranted.type, 'noul');

  const mapped = toKronisResponse({
    model: 'laya-onnx',
    usage: { input_tokens: 142, output_tokens: 2 },
    answers: {
      activity: {
        type: 'choice',
        choice: 'clinical.microscopy',
        probabilities: { 'clinical.microscopy': 0.93, continue_current: 0.07 },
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

  const stayed = toKronisResponse({
    model: 'laya-onnx',
    usage: { input_tokens: 140, output_tokens: 2 },
    answers: {
      activity: {
        type: 'choice',
        choice: 'continue_current',
        probabilities: { continue_current: 0.72, 'break.rest': 0.28 },
        answer_confidence: 0.72,
      },
      switch_warranted: {
        type: 'noul',
        noul: 0.65,
        answer_confidence: 0.65,
      },
    },
  });

  assert.equal(stayed.choice, 'unknown');
  assert.equal(stayed.confidence, 0.0);
  assert.ok(stayed.evidence.includes('laya:stay'));
});
