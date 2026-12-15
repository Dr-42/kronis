const MAX_CHOICES = 15;

/**
 * Normalizes and caps activity choice candidates so @receptron/laya stays well inside its
 * 192-token head limit while preserving Stage-1 pattern priors, recent blocks, and core tasks.
 */
export function selectDistinctChoices(req) {
  const rejected = new Set(
    (req?.state?.recent_rejections ?? []).map((s) => String(s).trim().toLowerCase())
  );
  const rawChoices = Array.isArray(req?.choices) ? req.choices : [];
  const byLower = new Map();
  for (const ch of rawChoices) {
    const label = typeof ch === 'string' ? ch.trim() : String(ch?.label ?? '').trim();
    if (!label || label.toLowerCase() === 'unknown') continue;
    const key = label.toLowerCase();
    if (rejected.has(key) || byLower.has(key)) continue;
    byLower.set(key, {
      label,
      contextGroup: typeof ch === 'object' && ch?.context_group ? String(ch.context_group).trim() : null,
    });
  }

  const selected = [];
  const pickedLower = new Set();
  const pushIfAvailable = (label) => {
    const key = String(label ?? '').trim().toLowerCase();
    if (!key || key === 'unknown' || rejected.has(key) || pickedLower.has(key)) return;
    if (selected.length >= MAX_CHOICES) return;
    const entry = byLower.get(key) ?? { label: String(label).trim(), contextGroup: null };
    pickedLower.add(key);
    selected.push(entry);
  };

  for (const p of req?.state?.pattern_priors ?? []) {
    pushIfAvailable(p.label);
  }

  const canonicalPriority = [
    'coding',
    'study.pathology',
    'study.pdf',
    'study.anki',
    'clinical.microscopy',
    'clinical.rounds',
    'reading.physical',
    'reading.digital',
    'workout',
    'sleep',
    'break.rest',
    'Gaming',
    'Meal',
    'Chores',
  ];
  for (const c of canonicalPriority) {
    if (byLower.has(c.toLowerCase())) {
      pushIfAvailable(c);
    }
  }

  for (const entry of byLower.values()) {
    if (selected.length >= MAX_CHOICES) break;
    pushIfAvailable(entry.label);
  }

  return selected;
}

/**
 * Formats a compact state object (< 512 tokens) plus choice + noul questions
 * matching @receptron/laya's systemOne(state, questions) signature.
 */
export function buildLayaInputs(req) {
  const state = req?.state ?? {};
  const chosen = selectDistinctChoices(req);
  if (chosen.length === 0) {
    return null;
  }

  const compactState = {
    cluster: state.cluster_id ?? 'unknown',
    motion: state.motion_pattern ?? 'still',
    zone: state.location_zone ?? 'desk',
    app: state.digital_absent ? 'screen_off_or_absent' : (state.active_app ?? state.active_app_group ?? 'unknown'),
    app_group: state.active_app_group ?? 'none',
    time_of_day: state.circadian_band ?? 'day',
    hr_bpm: typeof state.hr_mean === 'number' && state.hr_mean > 0 ? Math.round(state.hr_mean) : null,
    steps: Number(state.steps_count ?? 0),
    current_block: state.active_block ?? null,
    pattern_priors: (state.pattern_priors ?? []).slice(0, 4).map((p) => ({
      label: p.label,
      score: Number(Number(p.prior_score ?? 0).toFixed(2)),
      n: p.support_count ?? 0,
    })),
  };

  const criteria = {};
  for (const item of chosen) {
    criteria[item.label] = item.contextGroup ? `${item.contextGroup} activity` : null;
  }

  const questions = {
    activity: {
      type: 'choice',
      instructions:
        'Select a DIFFERENT activity only if clear NEW sensor motion, active app, or zone evidence proves the user switched away from current_block. Avoid picking recent_rejections or noisy sedentary guesses.',
      criteria,
    },
    switch_warranted: {
      type: 'noul',
      instructions:
        'Is there strong NEW post-switch sensor/app evidence proving the user stopped current_block and began another activity?',
      criteria: {
        true: 'Clear NEW contextual/sensor evidence supports switching to a different activity block',
        false: 'Same sitting posture, weak cluster prior, ambiguous, or recently switched',
      },
    },
  };

  return { compactState, questions, chosen };
}

/**
 * Translates @receptron/laya's SystemOneResult into Kronis's SystemOneDecisionResponse.
 */
export function toKronisResponse(layaResult, modelTag = 'laya-onnx') {
  const act = layaResult?.answers?.activity;
  const sw = layaResult?.answers?.switch_warranted;
  if (!act || typeof act.choice !== 'string') {
    return {
      choice: 'unknown',
      confidence: 0.0,
      scores: [],
      model_version: modelTag,
      evidence: ['laya:no_choice'],
    };
  }

  const probsObj = act.probabilities && typeof act.probabilities === 'object' ? act.probabilities : {};
  const scores = Object.entries(probsObj)
    .map(([label, probability]) => ({
      label,
      probability: Number(probability) || 0,
    }))
    .sort((a, b) => b.probability - a.probability)
    .slice(0, 6);

  const answerConf = typeof act.answer_confidence === 'number'
    ? act.answer_confidence
    : (scores[0]?.probability ?? 0);
  const switchProb = typeof sw?.noul === 'number' ? sw.noul : 0.75;

  // Dampen whenever Laya's switch_warranted noul gate is below 0.55 so low-conviction guesses stay suppressed.
  const calibratedConf =
    switchProb < 0.55
      ? Math.min(answerConf, Math.max(0.18, answerConf * 0.45 + switchProb * 0.25))
      : answerConf;

  return {
    choice: act.choice,
    confidence: Math.max(0, Math.min(1, calibratedConf)),
    scores,
    model_version: modelTag,
    evidence: [
      `laya:p=${answerConf.toFixed(2)}`,
      `laya:switch_noul=${switchProb.toFixed(2)}`,
      `tokens:${layaResult?.usage?.input_tokens ?? 0}`,
    ],
  };
}
