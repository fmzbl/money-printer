import pandas as pd, numpy as np
from collections import defaultdict
DF = pd.read_parquet('predictions_v2.parquet').sort_values('win_start')
p = DF.proba_up_cal.to_numpy()
u = DF.up_at_120.to_numpy()
d = DF.dn_at_120.to_numpy()
y = DF.outcome_up.to_numpy()
up = p/(u) - 1 > (1-p)/d - 1
side = np.where(up, p, 1-p)
fill = np.where(up, u, d)
w = DF.win_start.to_numpy()
mask = (side>=0.6)&(fill>=0.18)&(fill<=0.75)
sub = DF.loc[mask]
won = ((y==1)==up)[mask]
mf = fill[mask]
dd = defaultdict(lambda: [0,0])
for i in range(len(sub)):
    dd[sub.win_start.iloc[i]//86400][0]+=1; dd[sub.win_start.iloc[i]//86400][1]+=won[i]
days=sorted(dd)
wrs=[dd[d][1]/dd[d][0] for d in days]
print(f"days={len(days)} day-WR mean={np.mean(wrs):.3f} min={min(wrs):.3f} max={max(wrs):.3f} days>0.6={sum(x>0.6 for x in wrs)}/{len(days)}")
dw = defaultdict(lambda:[0,0])
for i in range(len(sub)):
    dw[sub.win_start.iloc[i]//604800][0]+=1; dw[sub.win_start.iloc[i]//604800][1]+=won[i]
wrs2=[dw[k][1]/dw[k][0] for k in sorted(dw)]
print(f"weeks={len(wrs2)} week-WR mean={np.mean(wrs2):.3f} min={min(wrs2):.3f} weeks>0.6={sum(x>0.6 for x in wrs2)}/{len(wrs2)}")
