/* Image-build only: this account has a single container UID, so chown cannot work. */
int chown(const char*p,unsigned u,unsigned g){return 0;}
int lchown(const char*p,unsigned u,unsigned g){return 0;}
int fchown(int f,unsigned u,unsigned g){return 0;}
int fchownat(int d,const char*p,unsigned u,unsigned g,int f){return 0;}
