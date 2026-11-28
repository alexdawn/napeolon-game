"""Markdown table of the homogeneous cells: stand-in win rate (95% CI half-width), score, turn limits."""
import re, math, os
os.chdir(os.path.dirname(os.path.abspath(__file__)))
def cell(name):
    if not os.path.exists(f'{name}/results.csv'): return '—'
    ls = [l for l in open(f'{name}.txt').read().splitlines() if not l.startswith('resuming')]
    tl = int(re.search(r'(\d+) hit the turn limit', ls[0]).group(1))
    for l in ls[2:]:
        p = l.split()
        if len(p) > 4 and p[1].isdigit() and ('human=' in p[0] or p[0] == 'greedy:attack_threshold=0.7'):
            n, w, s = int(p[1]), int(p[2]), float(p[3]); r = w / n
            return f'{r:.3f} ±{1.96*math.sqrt(r*(1-r)/n):.3f} / {s:.2f} / {tl}'
for kind in ['GG', 'GM']:
    print(f'\n{kind}: win rate ±95% CI / placement score / turn limits\n')
    print('| AI personalities | off | Easy | Normal | Hard | Expert |\n|---|---|---|---|---|---|')
    for ps in ['neutral', 'vengeful', 'trusting', 'opportunist', 'fearful', 'mixed']:
        row = [cell(f'hom-{kind}-off') if ps == 'neutral' else '']
        row += [cell(f'hom-{kind}-{ps}-{lv}') for lv in ['easy', 'normal', 'hard', 'expert']]
        print(f'| {ps} | ' + ' | '.join(row) + ' |')
    if kind == 'GM':
        print('| neutral, mercy off | | ' + cell('hom-GM-neutral-easy-nomercy') + ' | ' + cell('hom-GM-neutral-normal-nomercy') + ' | | |')
