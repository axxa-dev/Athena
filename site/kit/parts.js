// What a page is made of. Each part gives HTML; a text may hold HTML of its own. site.js puts them together, build.js writes them.
export const escape = value => String(value).replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;').replaceAll('"', '&quot;');

export const mark = size => '<img src="/assets/mark.svg" alt="" width="' + size + '" height="' + size + '">';
export const link = (href, words) => '<a class="text-link" href="' + href + '">' + words + '</a>';
export const image = (src, width, height, alt, more = '') => '<img src="' + src + '" width="' + width + '" height="' + height + '"' + more + ' alt="' + escape(alt) + '">';

const paragraphs = text => [text ?? []].flat().map(words => /^\s*</.test(words) && !/^\s*<(a|b|em|code|kbd)\b/.test(words) ? words : '<p>' + words + '</p>').join('\n');
const eyebrow = words => '<div class="eyebrow"><i></i> ' + [words].flat().join(' <span> / </span> ') + '</div>';
// ['One line', 'and the bright one'], or a text with its own <em>.
const lines = title => Array.isArray(title) ? title[0] + '<br><em>' + title[1] + '</em>' : title;
const intro = ({ label, title }) => eyebrow(label) + '\n<h2>' + lines(title) + '</h2>';

/* ---------- sections: { id, kind, html } ---------- */

// The first thing seen. `scene` is the picture: the only part that is made anew for each site.
export const hero = ({ label, title, text, actions, scene }) => ({ id: 'hero', kind: 'hero', label: 'intro', html:
  '<div class="art" aria-hidden="true">\n' + scene + '\n</div>\n<div class="wrap">\n' + eyebrow(label) + '\n<h1 id="intro">' + lines(title) + '</h1>\n<p>' + text + '</p>\n<div class="actions">' +
  actions.map(([href, words], at) => '<a class="' + (at ? 'ghost' : 'primary') + '" href="' + href + '">' + words + '</a>').join('') + '</div>\n</div>\n' +
  '<div class="horizon wrap"><b></b><span>Scroll to explore ↓</span><button id="motion" aria-label="Pause background animation" title="Pause background animation">' +
  '<svg width="16" height="16" viewBox="0 0 16 16" stroke="currentColor" stroke-width="1.5" fill="none" aria-hidden="true"><path d="M5 2v12M11 2v12"/></svg></button></div>' });

// A heading over what follows it.
export const chapter = ({ id, label, title, lead, body }) => ({ id, kind: 'wrap chapter', html:
  intro({ label, title }) + (lead ? '\n<p class="lead">' + lead + '</p>' : '') + '\n' + body });
// The heading at the left, its text at the right, and what follows under both.
export const wide = ({ id, label, title, text, body }) => ({ id, kind: 'wrap chapter', html:
  '<div class="head">\n<div>' + intro({ label, title }) + '</div>\n<div>' + paragraphs(text) + '</div>\n</div>\n' + body });
// Words at the left, something else at the right.
export const split = ({ id, label, title, text, beside }) => ({ id, kind: 'wrap chapter split', html:
  '<div>\n' + intro({ label, title }) + '\n' + paragraphs(text) + '\n</div>\n' + beside });
export const article = ({ id, title, text }) => ({ id, tag: 'article', kind: 'wrap prose note', html: '<h2>' + title + '</h2>\n' + paragraphs(text) });
export const plain = ({ id, html }) => ({ id, kind: 'wrap', html });

/* ---------- what goes in a section ---------- */

export const steps = list => '<div class="steps">\n' + list.map(([label, title, text, more]) =>
  '<article><span>' + label + '</span><h3>' + title + '</h3><p>' + text + '</p>' + (more ?? '') + '</article>').join('\n') + '\n</div>';
export const questions = list => '<div class="questions">\n' + list.map(([question, answer], at) =>
  '<details' + (at ? '' : ' open') + '><summary>' + question + '</summary><p>' + answer + '</p></details>').join('\n') + '\n</div>';

// The same terms for every project. `names`: what is kept back, besides the name itself.
export const license = ({ name, repo, names, more = '', figure }) => split({
  id: 'license', label: 'License', title: ['Free to use,', 'free to change'],
  text: [
    name + ' is open source under the Apache License 2.0. You may use it, change it and share it, also as part of something you sell.' + more,
    'Whoever passes it on, or something made from it, passes on its ' + link('https://github.com/' + repo + '/blob/main/NOTICE', 'NOTICE') + ' too. The name ' + name + ', ' + names + ' are not given for the name or mark of another product.',
    '<div>' + link('https://github.com/' + repo + '/blob/main/LICENSE', 'Read the license ↗') + '</div>',
  ],
  beside: figure,
});
export const badge = (href, html) => '<a class="badge" href="' + href + '">' + html + '</a>';
// Filled by stars() of page.js from the worker, so a visitor asks nothing of GitHub.
export const stars = repo => badge('https://github.com/' + repo, 'GitHub <span id="stars" aria-label="Stars">★</span>');
