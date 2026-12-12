<template>
  <svg class="auth-landscape" viewBox="0 0 1440 310" preserveAspectRatio="none" aria-hidden="true" focusable="false">
    <path opacity=".40" d="M0 38C160 55 218 180 404 187S608 125 821 157 1017 210 1224 92Q1339 26 1440 16V310H0Z" />
    <path opacity=".53" d="M0 0C195 128 233 137 395 146S700 257 905 217 1242 87 1440 104V310H0Z" />
    <path opacity=".68" d="M0 136C114 88 236 101 373 181S623 285 843 211 1242 143 1440 179V310H0Z" />
    <path d="M0 171C243 155 383 276 601 263S807 237 1007 248 1272 204 1440 132V310H0Z" />
    <path d="M0 224C166 167 354 219 507 263S812 294 945 268 1263 196 1440 224V310H0Z" />
  </svg>
</template>

<style scoped>
.auth-landscape {
  display: var(--auth-landscape-display);
  position: absolute;
  inset: auto 0 0;
  pointer-events: none;
  width: 100%;
  height: min(33vh, 29vw);
  fill: color-mix(in srgb, var(--accent) 6%, transparent);
  stroke: color-mix(in srgb, var(--accent) 8%, transparent);
}
@media (forced-colors: active), (max-height: 460px) { .auth-landscape { display: none; } }
</style>
