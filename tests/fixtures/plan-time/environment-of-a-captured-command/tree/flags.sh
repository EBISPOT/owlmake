# The assignments of the make this runs under, and how many makes that is.
case $MAKEFLAGS in
*" -- "*) echo "given at level $MAKELEVEL: ${MAKEFLAGS#* -- }" ;;
*) echo "nothing given, level '$MAKELEVEL'" ;;
esac
