#!/usr/bin/env python3
"""Check the distributed offline reference without a browser or network."""
import argparse
from html.parser import HTMLParser
import json
import re
from pathlib import Path
import sys
from urllib.parse import unquote, urlsplit


class Page(HTMLParser):
    def __init__(self, path):
        super().__init__(convert_charrefs=True)
        self.path = path
        self.anchors = set()
        self.duplicate_ids = []
        self.ids = set()
        self.links = []
        self.examples = []
        self.pre_depth = 0
        self.example = None
        self.feed(path.read_text(encoding='utf-8'))
        self.close()

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if attrs.get('id'):
            if attrs['id'] in self.ids:
                self.duplicate_ids.append((attrs['id'], self.getpos()[0]))
            self.ids.add(attrs['id'])
        for name in (('id', 'name') if tag == 'a' else ('id',)):
            if attrs.get(name):
                self.anchors.add(attrs[name])
        for name in ('href', 'src'):
            if attrs.get(name):
                self.links.append((attrs[name], self.getpos()[0]))
        if tag == 'pre':
            self.pre_depth += 1
        elif tag == 'code' and self.pre_depth and 'language-json' in attrs.get('class', '').split():
            self.example = (self.getpos()[0], [], attrs.get('data-expected'),
                            attrs.get('data-interaction'))

    def handle_endtag(self, tag):
        if tag == 'code' and self.example is not None:
            line, chunks, expected, interaction = self.example
            self.examples.append((line, ''.join(chunks), expected, interaction))
            self.example = None
        elif tag == 'pre':
            self.pre_depth -= 1

    def handle_data(self, text):
        if self.example is not None:
            self.example[1].append(text)


def validate_interaction(check):
    """Validate test metadata independently of the schema JSON."""
    def state_map(value):
        return (isinstance(value, dict) and bool(value)
                and all(isinstance(path, str) and path.startswith(('$/data/', '$/widgets/'))
                        for path in value))

    if not isinstance(check, dict) or set(check) != {'initial', 'steps'}:
        raise ValueError('interaction must contain initial and steps')
    if not state_map(check['initial']) or not isinstance(check['steps'], list) or not check['steps']:
        raise ValueError('interaction requires initial state and nonempty steps')
    for step in check['steps']:
        if not isinstance(step, dict):
            raise ValueError('interaction step must be an object')
        event = step.get('event')
        if not isinstance(event, str):
            raise ValueError('interaction step requires an event name')
        if event in ('mouse:down', 'mouse:up'):
            if set(step) - {'event', 'column', 'row', 'expect'} or any(
                    type(step.get(key)) is not int or not 0 <= step[key] < limit
                    for key, limit in (('column', 80), ('row', 24))):
                raise ValueError('invalid interaction mouse coordinates or fields')
        elif re.fullmatch(r'(?:key|release):(?:[a-z0-9]|enter|left|right|up|down|tab|backspace|escape|space)', event):
            if set(step) - {'event', 'expect'}:
                raise ValueError('unexpected interaction key fields')
        else:
            raise ValueError(f'unsupported interaction event: {event}')
        if 'expect' in step and not state_map(step['expect']):
            raise ValueError('invalid interaction expected state')
    if 'expect' not in check['steps'][-1]:
        raise ValueError('final interaction step must assert state')


def verify(root, runtime_examples=None):
    docs = (root / 'docs/offline').resolve()
    pages = {path.resolve(): Page(path) for path in sorted(docs.rglob('*.html'))}
    errors = []
    link_count = example_count = search_count = 0
    render_examples = []

    def check_link(origin, href, line):
        nonlocal link_count
        parts = urlsplit(href)
        if parts.scheme or parts.netloc:
            return  # External hyperlinks are not fetched.
        link_count += 1
        target = (origin.parent / unquote(parts.path)).resolve() if parts.path else origin
        if target.is_dir():
            target = target / 'index.html'
        try:
            target.relative_to(docs)
        except ValueError:
            errors.append(f'{origin.relative_to(docs)}:{line}: link escapes offline manual: {href}')
            return
        if not target.is_file():
            errors.append(f'{origin.relative_to(docs)}:{line}: missing local target: {href}')
        elif parts.fragment and target in pages and unquote(parts.fragment) not in pages[target].anchors:
            errors.append(f'{origin.relative_to(docs)}:{line}: missing anchor: {href}')

    if not pages or docs / 'index.html' not in pages:
        errors.append('Offline manual/index.html missing')
    for path, page in pages.items():
        for duplicate, line in page.duplicate_ids:
            errors.append(f'{path.relative_to(docs)}:{line}: duplicate id: {duplicate}')
        for href, line in page.links:
            check_link(path, href, line)
        for line, text, expected, interaction in page.examples:
            example_count += 1
            try:
                example = json.loads(text)
                # Widget leaf pages use complete nodes or layered documents.
                # Property/type pages and action snippets are intentionally not
                # executed by the rendering tests.
                if (path.parent == docs / 'reference'
                        and re.fullmatch(r'(?:rw|r|y)[A-Z][A-Za-z0-9]*', path.stem)
                        and isinstance(example, dict)
                        and ('type' in example or 'layers' in example)):
                    render_examples.append({
                        'page': path.relative_to(docs).as_posix(),
                        'line': line, 'schema': example, 'kind': 'widget',
                    })
                    if interaction is not None:
                        check = json.loads(interaction)
                        validate_interaction(check)
                        render_examples.append({
                            'page': path.relative_to(docs).as_posix(),
                            'line': line, 'schema': example, 'kind': 'interaction',
                            'interaction': check,
                        })
                elif interaction is not None:
                    raise ValueError('data-interaction requires a complete widget example')
                elif (path.parent == docs / 'reference'
                        and (path.stem == 'map' or path.stem.startswith((
                            'expr-', 'fn-path.', 'fn-array.', 'fn-text.',
                            'fn-json.', 'fn-format.')))
                        and isinstance(example, dict) and len(example) == 1
                        and next(iter(example)).startswith('$')):
                    render_examples.append({
                        'page': path.relative_to(docs).as_posix(),
                        'line': line, 'schema': example, 'kind': 'expression',
                        **({'expected': json.loads(expected)} if expected is not None else {}),
                    })
                elif (path.stem == 'expr-if' and isinstance(example, dict)
                        and 'actions' in example and 'on_global' in example):
                    render_examples.append({
                        'page': path.relative_to(docs).as_posix(),
                        'line': line, 'schema': example, 'kind': 'conditional_action',
                    })
            except ValueError as exc:
                errors.append(f'{path.relative_to(docs)}:{line}: invalid example or verification metadata: {exc}')

    search = docs / 'search.js'
    try:
        source = search.read_text(encoding='utf-8')
        prefix = 'const entries='
        if not source.startswith(prefix):
            raise ValueError('missing entries declaration')
        entries, _ = json.JSONDecoder().raw_decode(source[len(prefix):])
        if not isinstance(entries, list) or not entries:
            raise ValueError('search index must be a nonempty array')
        for entry in entries:
            if not isinstance(entry, dict) or not all(isinstance(entry.get(k), str) and entry[k] for k in ('name', 'path', 'category')):
                raise ValueError(f'invalid search entry: {entry!r}')
            search_count += 1
            check_link(search, entry['path'], 1)
    except (OSError, ValueError) as exc:
        errors.append(f'search.js: {exc}')

    if runtime_examples is not None:
        runtime_examples.parent.mkdir(parents=True, exist_ok=True)
        runtime_examples.write_text(json.dumps(render_examples, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
        for kind in ('widget', 'expression', 'conditional_action', 'interaction'):
            print(f'{kind} examples for runtime verification: {sum(item["kind"] == kind for item in render_examples)}')
    print(f'Offline reference: {len(pages)} HTML pages, {link_count} local links, '
          f'{example_count} JSON examples, {search_count} search entries')
    for error in errors:
        print(error, file=sys.stderr)
    print(f'Offline reference: {"FAIL" if errors else "PASS"} ({len(errors)} errors)')
    return bool(errors)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root', nargs='?', type=Path, default=Path(__file__).resolve().parent.parent)
    parser.add_argument('--runtime-examples', type=Path, help='Write widget, pure expression, conditional action and interaction examples for Rust tests')
    args = parser.parse_args()
    sys.exit(verify(args.root.resolve(), args.runtime_examples))
