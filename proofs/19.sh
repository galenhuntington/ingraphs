#! /usr/bin/env bash
# Successors still requires a lot of RAM. Cull's input is now bounded.
# Optional argument: a NEW output directory. Never overwrite prior proof data.
set -euo pipefail
graphy=${GRAPHY_BINARY:-graphy-u256}
export RAYON_NUM_THREADS=${RAYON_NUM_THREADS:-6}
if (( $# > 1 )); then echo "Usage: $0 [NEW_OUTPUT_DIRECTORY]" >&2; exit 2; fi
if (( $# )); then
    proof_dir=$1
    mkdir -- "$proof_dir"
else
    mkdir -p output
    proof_dir=$(mktemp -d output/proof19.XXXXXX)
fi
echo "Proof data: $proof_dir" >&2
# A real pipeline with pipefail checks geng's exit status. Process substitution
# <(geng ...) would silently admit a truncated enumeration after producer failure.
geng -q 19 19:19 | "$graphy" cull --batch-size 4096 --survivors -l 5834633082839331358986345609129888619709866180608,2475880078570760549798248447,2911663259975908822810804694042531567760184442880,719338325281561400422974116194095857241549671928,80104192361848815189535134922490160549084553735,353960215343020541374858140025364730148190946303 19 /dev/stdin > "$proof_dir/19.txt.partial"
mv -- "$proof_dir/19.txt.partial" "$proof_dir/19.txt"
# ~40m -> 3167600 graphs
# Save completed levels, keep fast labels, and give each stage all six workers.
# Merely finding a file is NOT a resume/completion certificate; rerunning this
# script deliberately requires a fresh directory.
for edges in {20..30}; do
    "$graphy" successors -i 19 "$proof_dir/$((edges-1)).txt" > "$proof_dir/$edges.txt.partial"
    mv -- "$proof_dir/$edges.txt.partial" "$proof_dir/$edges.txt"
    wc -l "$proof_dir/$edges.txt" >&2
done
# better part of a day -> 1001370 graphs
"$graphy" cull --survivors -l 338963483585477917823806674308463329280,1450094719218385684674869763255385028948750499840,2911607507092180282070747077019774059023498867489,2912277958023734980912113753864827147611132782924,5835260369016385032564394210180452739719549284871,2911921128405528531508304423805098265945191850820,2911607507092180304978008963655689845816720449955,5834733455440866164936590378939694839832852536839,2911921118962068496992281526193464052393240079116,5834633092410065014278827119667963784254340227148,11462506170499317847875944756339360023948342879,5835260371904973934503746533644572296272034542316,5834633092410065034558760647314704359962216031748,2912277261133428667159028704122075781228739074654,2911921150183884252400462896890237125970479042846,2911629828616692705880583941430802380086940272972,2911607507093343387080996051059100042740705009921,1450251540424376525942330369897649914393246301108 19 "$proof_dir/30.txt" > "$proof_dir/survivors-30.txt.partial"
mv -- "$proof_dir/survivors-30.txt.partial" "$proof_dir/survivors-30.txt"
# ~3m -> 0 graphs at 30 edges
if [[ -s "$proof_dir/survivors-30.txt" ]]; then
    echo "Survivors remain; upper bound NOT verified." >&2
    exit 1
fi
echo "Verified: no universal ingraph on 19 vertices has 30 or more edges."
