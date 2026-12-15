const MAX_CHOICES = 8;

const CHOICE_HINTS = {
  'coding': 'programming in IDE, vscode, terminal, code editor',
  'study.pathology': 'reading pathology textbook PDF, slides, microscope',
  'study.pdf': 'reading PDF documents or textbook',
  'study.anki': 'reviewing flashcards in Anki',
  'clinical.microscopy': 'microscopy or cytology slide work',
  'clinical.rounds': 'walking hospital clinical rounds',
  'clinical.opd': 'outpatient clinic duty',
  'clinical.admin': 'hospital administrative paperwork',
  'admin.academic': 'academic thesis submission or university forms',
  'reading.physical': 'reading a physical book',
  'reading.digital': 'reading articles or web browser',
  'Gaming': 'playing video game, Silksong, Steam',
  'Qubitick': 'Qubitick research, technical notes, exploration',
  'Guntu': 'personal routine or Guntu downtime',
  'Chores': 'household chores, waking up, getting ready',
  'Cooking': 'cooking food in kitchen',
  'Conference': 'attending conference, lecture, or meeting',
  'break.meal': 'eating lunch, dinner, breakfast, or coffee',
  'break.rest': 'short break relaxing away from desk',
  'commute': 'commuting or travelling',
  'workout': 'physical exercise or workout',
  'sleep': 'sleeping in bed, minimal motion, resting HR',
};

function sanitizeTitleHint(title, label) {
  const clean = String(title ?? '').trim();
  if (!clean) return null;
  if (clean.toLowerCase() === label.toLowerCase()) return null;
  if (clean.length > 28) return null;
  return clean;
}

function describeChoice(entry) {
  const label = entry.label;
  const base =
    CHOICE_HINTS[label] ??
    CHOICE_HINTS[Object.keys(CHOICE_HINTS).find((k) => k.toLowerCase() === label.toLowerCase())];
  const titles = (Array.isArray(entry.recentTitles) ? entry.recentTitles : [])
    .map((t) => sanitizeTitleHint(t, label))
    .filter(Boolean)
    .slice(0, 2);

  if (base && titles.length > 0) {
    return `${base} (${titles.join(', ')})`;
  }
  if (base) return base;
  if (titles.length > 0) {
    return `${label.replace(/[._]/g, ' ')}: ${titles.join(', ')}`;
  }
  if (entry.contextGroup) {
    return `${label.replace(/[._]/g, ' ')} at ${entry.contextGroup}`;
  }
  return label.replace(/[._]/g, ' ');
}

function contextRelevantLabels(state) {
  const out = [];
  const appGroup = String(state?.active_app_group ?? '').toLowerCase();
  const app = String(state?.active_app ?? '').toLowerCase();
  const zone = String(state?.location_zone ?? '').toLowerCase();
  const digitalAbsent = Boolean(state?.digital_absent);

  if (!digitalAbsent) {
    if (appGroup === 'ide' || appGroup === 'terminal') out.push('coding', 'Qubitick');
    if (appGroup === 'reader') out.push('study.pathology', 'study.pdf', 'reading.digital');
    if (appGroup === 'anki') out.push('study.anki');
    if (appGroup === 'gaming') out.push('Gaming');
    if (appGroup === 'browser') out.push('Qubitick', 'reading.digital', 'admin.academic', 'study.pathology');
    if (app.includes('conference') || app.includes('meet') || app.includes('zoom')) out.push('Conference');
  }
  if (zone.includes('hospital') || zone.includes('clinic') || zone.includes('lab')) {
    out.push('clinical.rounds', 'clinical.microscopy', 'study.pathology', 'Conference');
  }
  if (state?.motion_pattern === 'high_exertion' || zone.includes('gym')) {
    out.push('workout');
  }
  if (state?.circadian_band === 'night' && digitalAbsent) {
    out.push('sleep');
  }
  return out;
}

/**
 * Normalizes and curates up to 8 high-value activity switch candidates (excluding `active_block`
 * and rejected labels) so `@receptron/laya` stays well inside its 192-token head limit without
 * truncating prompt instructions or wasting softmax mass on unused types.
 */
export function selectDistinctChoices(req) {
  const rejected = new Set(
    (req?.state?.recent_rejections ?? []).map((s) => String(s).trim().toLowerCase())
  );
  const activeLower = String(req?.state?.active_block ?? '').trim().toLowerCase();
  const rawChoices = Array.isArray(req?.choices) ? req.choices : [];
  const byLower = new Map();

  for (const ch of rawChoices) {
    const label = typeof ch === 'string' ? ch.trim() : String(ch?.label ?? '').trim();
    if (!label) continue;
    const key = label.toLowerCase();
    if (key === 'unknown' || key === 'wrong label' || key === activeLower || rejected.has(key) || byLower.has(key)) {
      continue;
    }
    byLower.set(key, {
      label,
      contextGroup: typeof ch === 'object' && ch?.context_group ? String(ch.context_group).trim() : null,
      usageCount: typeof ch === 'object' && Number.isFinite(ch?.usage_count) ? Number(ch.usage_count) : 0,
      recentTitles: typeof ch === 'object' && Array.isArray(ch?.recent_titles) ? ch.recent_titles : [],
    });
  }

  const selected = [];
  const pickedLower = new Set();
  const pushIfAvailable = (label) => {
    const key = String(label ?? '').trim().toLowerCase();
    if (!key || key === 'unknown' || key === activeLower || rejected.has(key) || pickedLower.has(key)) return;
    if (selected.length >= MAX_CHOICES) return;
    const entry = byLower.get(key);
    if (!entry) return;
    pickedLower.add(key);
    selected.push(entry);
  };

  for (const c of contextRelevantLabels(req?.state)) {
    pushIfAvailable(c);
  }
  for (const p of req?.state?.pattern_priors ?? []) {
    if ((p?.prior_score ?? 0) >= 0.48) {
      pushIfAvailable(p.label);
    }
  }
  for (const entry of byLower.values()) {
    if (entry.usageCount > 0) {
      pushIfAvailable(entry.label);
    }
  }

  const fallbackOrder = [
    'coding',
    'study.pathology',
    'break.meal',
    'break.rest',
    'Chores',
    'Gaming',
    'workout',
    'sleep',
  ];
  for (const c of fallbackOrder) {
    pushIfAvailable(c);
  }
  for (const entry of byLower.values()) {
    if (selected.length >= MAX_CHOICES) break;
    pushIfAvailable(entry.label);
  }

  return selected;
}

function buildObservableContextText(state) {
  const digitalAbsent = Boolean(state.digital_absent);
  const zone = state.location_zone || 'desk';
  const tod = state.circadian_band || 'day';
  const motion = String(state.motion_pattern || 'still').replace(/_/g, ' ');

  let compPart;
  if (digitalAbsent) {
    compPart = 'Screen is off and user is away from desk';
  } else {
    const app = state.active_app || state.active_app_group || 'computer';
    const grp = state.active_app_group && state.active_app_group !== 'none' ? ` (${state.active_app_group})` : '';
    compPart = `User is actively on computer using ${app}${grp}`;
  }

  const effectivePosture = !digitalAbsent && motion === 'still' ? 'working at desk' : motion;
  const parts = [`${compPart} in ${zone} during ${tod}.`, `Posture is ${effectivePosture}.`];
  if (Number(state.steps_count ?? 0) > 0) {
    parts.push(`Steps observed: ${Number(state.steps_count)}.`);
  }
  if (typeof state.hr_mean === 'number' && state.hr_mean > 0) {
    parts.push(`Heart rate: ${Math.round(state.hr_mean)} bpm.`);
  }
  return parts.join(' ');
}

/**
 * Formats an evidence-only natural-language state (never leaking raw `active_block` or
 * noisy `cluster-phys-0000` labels into attention) + compact behavioral choice criteria
 * with a `continue_current` stay anchor inside @receptron/laya's 192-token head budget.
 */
export function buildLayaInputs(req) {
  const state = req?.state ?? {};
  const chosen = selectDistinctChoices(req);
  if (chosen.length === 0) {
    return null;
  }

  const compactState = buildObservableContextText(state);
  const criteria = {
    continue_current: 'screen off, away from desk, idle, or no clear new switch',
  };
  for (const item of chosen) {
    criteria[item.label] = describeChoice(item);
  }

  const questions = {
    activity: {
      type: 'choice',
      instructions:
        'Which activity best fits the observable computer, location, and movement evidence, or continue_current if unclear?',
      criteria,
    },
    switch_warranted: {
      type: 'noul',
      instructions:
        'Does concrete app, location, or movement evidence prove the user switched to a new activity?',
      criteria: {
        true: 'Strong active app, posture, or HR evidence of a new activity',
        false: 'Idle, sedentary, screen off, or ambiguous context',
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
    .filter(([label]) => label !== 'continue_current')
    .map(([label, probability]) => ({
      label,
      probability: Number(probability) || 0,
    }))
    .sort((a, b) => b.probability - a.probability)
    .slice(0, 6);

  const stayProb = Number(probsObj.continue_current ?? 0);
  const answerConf = typeof act.answer_confidence === 'number'
    ? act.answer_confidence
    : (scores[0]?.probability ?? 0);
  const switchProb = typeof sw?.noul === 'number' ? sw.noul : 0.75;

  if (act.choice === 'continue_current' || stayProb >= (scores[0]?.probability ?? 0)) {
    return {
      choice: 'unknown',
      confidence: 0.0,
      scores,
      model_version: modelTag,
      evidence: [
        'laya:stay',
        `laya:stay_p=${stayProb.toFixed(2)}`,
        `laya:switch_noul=${switchProb.toFixed(2)}`,
        `tokens:${layaResult?.usage?.input_tokens ?? 0}`,
      ],
    };
  }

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
