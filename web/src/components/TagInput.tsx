import { useId, useMemo, useState } from 'react';
import s from './TagInput.module.css';
import { Icon } from './Icon';
import { useI18n } from '../i18n';
import { useTags } from '../lib/hooks';
import { fuzzyFilter } from '../lib/fuzzy';

function normalize(t: string): string {
  return t.normalize('NFC').trim().replace(/\s+/g, ' ').toLowerCase();
}

/** Tag chips with fuzzy autocompletion over the existing tags. */
export function TagInput({
  value,
  onAdd,
  onRemove,
  placeholder,
  autoTags = [],
}: {
  value: string[];
  /** Tags assigned automatically from folder names (marked). */
  autoTags?: string[];
  onAdd: (tag: string) => void;
  onRemove?: (tag: string) => void;
  placeholder?: string;
}) {
  const { t } = useI18n();
  const tags = useTags();
  const [text, setText] = useState('');
  // -1 = the typed text itself; arrow keys move into the suggestions.
  const [active, setActive] = useState(-1);
  const [open, setOpen] = useState(false);
  const listId = useId();

  const suggestions = useMemo(() => {
    const all = (tags.data ?? []).filter((x) => !value.includes(x.name));
    return text.trim() ? fuzzyFilter(text, all, (x) => x.name) : all.slice(0, 8);
  }, [tags.data, text, value]);

  const add = (tag: string) => {
    const n = normalize(tag);
    if (n && !n.includes(',') && !value.includes(n)) onAdd(n);
    setText('');
    setActive(-1);
  };

  return (
    <div className={s.wrap}>
      <div className={s.box}>
        {value.map((tag) => (
          <span
            key={tag}
            className={s.chip}
            title={autoTags.includes(tag) ? t('tags.auto') : undefined}
          >
            {autoTags.includes(tag) && <Icon name="folder" size="0.9em" label={t('tags.auto')} />}
            {tag}
            {onRemove && (
              <button
                type="button"
                className={s.chipRemove}
                aria-label={`${t('common.remove')}: ${tag}`}
                onClick={() => onRemove(tag)}
              >
                <Icon name="close" size="1em" />
              </button>
            )}
          </span>
        ))}
        <input
          className={s.input}
          value={text}
          placeholder={placeholder ?? t('tags.add')}
          role="combobox"
          aria-expanded={open && suggestions.length > 0}
          aria-controls={listId}
          aria-autocomplete="list"
          onFocus={() => setOpen(true)}
          onBlur={() => window.setTimeout(() => setOpen(false), 150)}
          onChange={(e) => {
            setText(e.target.value);
            setActive(-1);
            setOpen(true);
          }}
          onKeyDown={(e) => {
            if (e.key === 'ArrowDown') {
              e.preventDefault();
              setActive((a) => Math.min(a + 1, suggestions.length - 1));
            } else if (e.key === 'ArrowUp') {
              e.preventDefault();
              setActive((a) => Math.max(a - 1, -1));
            } else if (e.key === 'Enter' || e.key === ',') {
              e.preventDefault();
              const pick = active >= 0 ? suggestions[active] : undefined;
              if (pick) add(pick.name);
              else if (text.trim()) add(text);
            } else if (e.key === 'Tab' && text.trim() && suggestions[0]) {
              // Tab completes to the best suggestion.
              e.preventDefault();
              add(suggestions[0].name);
            } else if (e.key === 'Backspace' && !text && value.length && onRemove) {
              onRemove(value[value.length - 1]);
            } else if (e.key === 'Escape') {
              setOpen(false);
            }
          }}
        />
      </div>
      {open && suggestions.length > 0 && (
        <ul className={s.list} id={listId} role="listbox">
          {suggestions.map((x, i) => (
            <li
              key={x.name}
              role="option"
              aria-selected={i === active}
              className={s.option}
              onMouseDown={(e) => {
                e.preventDefault();
                add(x.name);
              }}
              onMouseEnter={() => setActive(i)}
            >
              <span>{x.name}</span>
              <span className={s.optionCount}>{x.count}</span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
