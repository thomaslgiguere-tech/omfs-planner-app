import numpy as np, sys
d = np.load(sys.argv[1])
for n in ('vis', 'coupe', 'union', 'coplanaire', 'ouvert', 'gros'):
    for k in 'AB':
        d[f'{n}_{k}v'].astype('<f4').tofile(f'{n}_{k}v.bin'); d[f'{n}_{k}t'].astype('<u4').tofile(f'{n}_{k}t.bin')
