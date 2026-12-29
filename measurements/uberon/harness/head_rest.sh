W=/home/user/uberon-work; export OM_BIN=$W/om/om-44036483 SUF=H
until [ -f $W/head_release.done ]; do sleep 5; done
for n in cur_map cur_taxa cur_tmpl cur_edit cur_bad cur_pat cur_pat2 sw_comp sw_comp2 sw_bri sw_pat local refresh cur_imp; do
  bash $W/bin/cases.sh om "om make" $n; T=$W/trees/${n}H.om; umount $T; rm -rf "$W/trees/${n:?}H.om" "$W/trees/${n:?}H.om.up" "$W/trees/${n:?}H.om.wk"; done
echo done > $W/head_cases.done
mkdir -p $W/results/before; mv $W/results/own_*.om.* $W/results/before/
sed 's#kept/written/#kept/written/#' $W/bin/own.sh > /dev/null; unset SUF; bash $W/bin/own.sh om "om make" own_text own_parents own_views own_edit own_diff own_clean own_subsets own_composite own_qc
echo done > $W/head_rest.done
