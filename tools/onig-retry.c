/* SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
 * SPDX-License-Identifier: GPL-3.0-or-later
 *
 * Searches as jq 1.8.1's `f_match` does (ONIG_SYNTAX_PERL_NG, UTF-8,
 * ONIG_OPTION_CAPTURE_GROUP and jq's letters), with a retry limit of the
 * case's choosing, for tools/regex-retry-diff.py. Built against the
 * Oniguruma in jq's tarball; the twin on Pathfinder's side is
 * crates/pathfinder-regex/examples/onig-retry.rs.
 *
 * One case a line on stdin, `PATTERN TEXT FLAGS LIMIT` (pattern and text
 * in hex, `-` when empty, flags jq's letters or `-`); one answer a line on stdout:
 * `match START END ...` (the match, then each group, -1 -1 if unset),
 * `none`, `error MESSAGE` or `compile MESSAGE`.
 */

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "oniguruma.h"

static int unhex(const char *hex, size_t n, unsigned char *out) {
  if (n == 1 && hex[0] == '-') return 0;
  if (n % 2) return -1;
  for (size_t i = 0; i < n; i += 2) {
    unsigned int b;
    if (sscanf(hex + i, "%2x", &b) != 1) return -1;
    out[i / 2] = (unsigned char)b;
  }
  return (int)(n / 2);
}

static void answer(char *line) {
  char *f[4];
  for (int i = 0; i < 4; i++) {
    f[i] = strtok(i ? NULL : line, " \n");
    if (!f[i]) { puts("bad case"); return; }
  }
  size_t pn = strlen(f[0]), tn = strlen(f[1]);
  unsigned char *pat = malloc(pn / 2 + 1), *txt = malloc(tn / 2 + 1);
  int pl = unhex(f[0], pn, pat), tl = unhex(f[1], tn, txt);
  if (pl < 0 || tl < 0) { puts("bad case"); free(pat); free(txt); return; }
  OnigOptionType options = ONIG_OPTION_CAPTURE_GROUP;
  for (const char *c = f[2]; *c && strcmp(f[2], "-"); c++) {
    switch (*c) {
    case 'g': break;
    case 'i': options |= ONIG_OPTION_IGNORECASE; break;
    case 'x': options |= ONIG_OPTION_EXTEND; break;
    case 'm': options |= ONIG_OPTION_MULTILINE; break;
    case 's': options |= ONIG_OPTION_SINGLELINE; break;
    case 'p': options |= ONIG_OPTION_MULTILINE | ONIG_OPTION_SINGLELINE; break;
    case 'l': options |= ONIG_OPTION_FIND_LONGEST; break;
    case 'n': options |= ONIG_OPTION_FIND_NOT_EMPTY; break;
    default: puts("bad flags"); free(pat); free(txt); return;
    }
  }
  regex_t *re;
  OnigErrorInfo ei;
  int r = onig_new(&re, pat, pat + pl, options, ONIG_ENCODING_UTF8,
                   ONIG_SYNTAX_PERL_NG, &ei);
  if (r != ONIG_NORMAL) {
    UChar s[ONIG_MAX_ERROR_MESSAGE_LEN];
    onig_error_code_to_str(s, r, &ei);
    printf("compile %s\n", s);
    free(pat); free(txt);
    return;
  }
  OnigMatchParam *mp = onig_new_match_param();
  onig_initialize_match_param(mp);
  onig_set_retry_limit_in_match_of_match_param(mp, strtoul(f[3], NULL, 10));
  OnigRegion *rg = onig_region_new();
  r = onig_search_with_param(re, txt, txt + tl, txt, txt + tl, rg,
                             ONIG_OPTION_NONE, mp);
  if (r >= 0) {
    printf("match");
    for (int i = 0; i < rg->num_regs; i++)
      printf(" %d %d", rg->beg[i], rg->end[i]);
    printf("\n");
  }
  else if (r == ONIG_MISMATCH)
    puts("none");
  else {
    UChar s[ONIG_MAX_ERROR_MESSAGE_LEN];
    onig_error_code_to_str(s, r);
    printf("error %s\n", s);
  }
  onig_region_free(rg, 1);
  onig_free_match_param(mp);
  onig_free(re);
  free(pat);
  free(txt);
}

int main(void) {
  OnigEncoding use[] = {ONIG_ENCODING_UTF8};
  onig_initialize(use, 1);
  char *line = NULL;
  size_t cap = 0;
  while (getline(&line, &cap, stdin) > 0) {
    answer(line);
    fflush(stdout);
  }
  free(line);
  onig_end();
  return 0;
}
